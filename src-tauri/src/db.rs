use crate::models::{
    AiModel, AiProvider, AiRule, AlertSettings, AuditLog, AuthType, GuardSettings, Host, HostMetric,
    InspectionReport, McpPermissionMode, McpRule, McpService, MetricDisk, MetricTop, NewMetric,
    Remediation, TerminalGuardSettings, TerminalRule,
};
use crate::util::now;
use rusqlite::OptionalExtension;
use rusqlite::{params, Connection, Row};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub struct Db {
    conn: Mutex<Connection>,
}

/// AI 对话列表摘要行（不加载完整历史，供历史对话列表轻量展示）。
#[derive(Debug, Clone)]
pub struct AiConversationSummaryRow {
    pub id: String,
    pub title: String,
    /// 毫秒时间戳
    pub created_at: u64,
    /// 毫秒时间戳
    pub updated_at: u64,
    pub has_messages: bool,
}

/// AI 对话完整记录（canonical 历史 / 任务台账 / 压缩记忆均存 JSON 串）。
#[derive(Debug, Clone)]
pub struct AiConversationRecord {
    pub id: String,
    pub host_id: String,
    pub title: String,
    pub history_json: String,
    pub plan_json: Option<String>,
    pub memory_json: Option<String>,
    /// 毫秒时间戳
    pub created_at: u64,
    /// 毫秒时间戳
    pub updated_at: u64,
}

/// 全局数据库入口：供凭据解密等非 Tauri 上下文直接读取数据库。
static GLOBAL_DB: OnceLock<Arc<Db>> = OnceLock::new();

pub fn init_global(db: Arc<Db>) {
    let _ = GLOBAL_DB.set(db);
}

pub fn global() -> Option<&'static Arc<Db>> {
    GLOBAL_DB.get()
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS hosts (
                 id          TEXT PRIMARY KEY,
                 name        TEXT NOT NULL,
                 address     TEXT NOT NULL,
                 port        INTEGER NOT NULL DEFAULT 22,
                 username    TEXT NOT NULL,
                 auth_type   TEXT NOT NULL DEFAULT 'key',
                 key_path    TEXT,
                 notes       TEXT,
                 created_at  INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS ai_providers (
                 id         TEXT PRIMARY KEY,
                 name       TEXT NOT NULL,
                 base_url   TEXT NOT NULL,
                 protocol   TEXT NOT NULL DEFAULT 'openai-compatible',
                 enabled    INTEGER NOT NULL DEFAULT 0,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS ai_models (
                 id          TEXT PRIMARY KEY,
                 provider_id TEXT NOT NULL,
                 label       TEXT NOT NULL,
                 model       TEXT NOT NULL,
                 is_active   INTEGER NOT NULL DEFAULT 0,
                 sort        INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS ai_rules (
                 id         TEXT PRIMARY KEY,
                 pattern    TEXT NOT NULL,
                 enabled    INTEGER NOT NULL DEFAULT 1,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS audit_logs (
                 id             TEXT PRIMARY KEY,
                 ts             INTEGER NOT NULL,
                 session_id     INTEGER,
                 host_id        TEXT NOT NULL,
                 host_label     TEXT NOT NULL,
                 tool_name      TEXT NOT NULL,
                 source         TEXT NOT NULL DEFAULT 'agent',
                 summary        TEXT NOT NULL,
                 permission_mode TEXT NOT NULL,
                 approval       TEXT NOT NULL,
                 status         TEXT NOT NULL,
                 result         TEXT,
                 duration_ms    INTEGER
             );
             CREATE TABLE IF NOT EXISTS settings (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS mcp_service (
                 id             INTEGER PRIMARY KEY CHECK (id = 1),
                 enabled        INTEGER NOT NULL DEFAULT 0,
                 host_ids       TEXT NOT NULL DEFAULT '[]',
                 permission_mode TEXT NOT NULL DEFAULT 'confirm',
                 token          TEXT,
                 port           INTEGER,
                 updated_at     INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS mcp_rules (
                 id         TEXT PRIMARY KEY,
                 pattern    TEXT NOT NULL,
                 enabled    INTEGER NOT NULL DEFAULT 1,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS terminal_rules (
                 id         TEXT PRIMARY KEY,
                 pattern    TEXT NOT NULL,
                 enabled    INTEGER NOT NULL DEFAULT 1,
                 builtin    INTEGER NOT NULL DEFAULT 0,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS inspection_reports (
                 id            TEXT PRIMARY KEY,
                 host_id       TEXT NOT NULL,
                 host_label    TEXT NOT NULL,
                 provider_id   TEXT NOT NULL,
                 provider_name TEXT NOT NULL,
                 model         TEXT NOT NULL,
                 status        TEXT NOT NULL,
                 risk_level    TEXT NOT NULL DEFAULT 'unknown',
                 summary       TEXT NOT NULL DEFAULT '',
                 markdown      TEXT NOT NULL DEFAULT '',
                 html          TEXT NOT NULL DEFAULT '',
                 email_sent    INTEGER NOT NULL DEFAULT 0,
                 webhook_sent  INTEGER NOT NULL DEFAULT 0,
                 source        TEXT NOT NULL DEFAULT 'manual',
                 notify_skip   TEXT,
                 error         TEXT,
                 created_at    INTEGER NOT NULL,
                 finished_at   INTEGER,
                 duration_ms   INTEGER
             );
             CREATE TABLE IF NOT EXISTS inspection_prefs (
                 host_id      TEXT PRIMARY KEY,
                 requirements TEXT NOT NULL DEFAULT '',
                 updated_at   INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS guard_events (
                 id         TEXT PRIMARY KEY,
                 host_id    TEXT NOT NULL,
                 rule       TEXT NOT NULL,
                 severity   TEXT NOT NULL,
                 message    TEXT NOT NULL,
                 details    TEXT NOT NULL DEFAULT '',
                 report_id  TEXT,
                 created_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_guard_events_host
                 ON guard_events(host_id, rule, created_at DESC);
             CREATE TABLE IF NOT EXISTS server_guard_events (
                 id         TEXT PRIMARY KEY,
                 host_id    TEXT NOT NULL,
                 rule       TEXT NOT NULL,
                 severity   TEXT NOT NULL,
                 message    TEXT NOT NULL,
                 metrics    TEXT NOT NULL DEFAULT '',
                 event_ts   INTEGER NOT NULL,
                 fetched_at INTEGER NOT NULL,
                 report_id  TEXT
             );
             CREATE INDEX IF NOT EXISTS idx_server_guard_pending
                 ON server_guard_events(host_id, report_id);
             CREATE TABLE IF NOT EXISTS remediations (
                 id             TEXT PRIMARY KEY,
                 report_id      TEXT NOT NULL UNIQUE,
                 host_id        TEXT NOT NULL,
                 host_label     TEXT NOT NULL,
                 provider_id    TEXT NOT NULL,
                 provider_name  TEXT NOT NULL,
                 model          TEXT NOT NULL,
                 intervention   TEXT NOT NULL DEFAULT '',
                 plan_markdown  TEXT NOT NULL DEFAULT '',
                 steps_json     TEXT NOT NULL DEFAULT '[]',
                 status         TEXT NOT NULL DEFAULT 'draft',
                 error          TEXT,
                 created_at     INTEGER NOT NULL,
                 started_at     INTEGER,
                 finished_at    INTEGER,
                 duration_ms    INTEGER
             );
             CREATE TABLE IF NOT EXISTS credentials (
                 owner_id   TEXT NOT NULL,
                 kind       TEXT NOT NULL,
                 secret_enc TEXT NOT NULL,
                 updated_at INTEGER NOT NULL,
                 PRIMARY KEY (owner_id, kind)
             );
             CREATE TABLE IF NOT EXISTS host_metrics (
                 id           INTEGER PRIMARY KEY AUTOINCREMENT,
                 host_id      TEXT NOT NULL,
                 ts           INTEGER NOT NULL,
                 cpu_percent  REAL NOT NULL DEFAULT 0,
                 load1        REAL NOT NULL DEFAULT 0,
                 mem_total_mb INTEGER NOT NULL DEFAULT 0,
                 mem_used_mb  INTEGER NOT NULL DEFAULT 0,
                 mem_percent  REAL NOT NULL DEFAULT 0,
                 disks_json   TEXT NOT NULL DEFAULT '[]',
                 top_json     TEXT NOT NULL DEFAULT '[]',
                 source       TEXT NOT NULL DEFAULT 'manual'
             );
             CREATE INDEX IF NOT EXISTS idx_metrics_host_ts ON host_metrics(host_id, ts DESC);
             CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_logs(ts DESC);
             CREATE TABLE IF NOT EXISTS ai_conversations (
                 id           TEXT PRIMARY KEY,
                 host_id      TEXT NOT NULL,
                 title        TEXT NOT NULL DEFAULT '',
                 history_json TEXT NOT NULL DEFAULT '[]',
                 plan_json    TEXT,
                 memory_json  TEXT,
                 created_at   INTEGER NOT NULL,
                 updated_at   INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_ai_conversations_host
                 ON ai_conversations(host_id, updated_at DESC);",
        )?;

        // 迁移：ai_models.context_window。旧库没有该列时补上，默认 128k；
        // 用户随后可在 AI 配置中按模型实际窗口调整。幂等，重复启动不会报错。
        let has_context_window = {
            let mut stmt = conn.prepare("PRAGMA table_info(ai_models)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut found = false;
            for name in rows {
                if name? == "context_window" {
                    found = true;
                    break;
                }
            }
            found
        };
        if !has_context_window {
            conn.execute(
                "ALTER TABLE ai_models ADD COLUMN context_window INTEGER NOT NULL DEFAULT 128000",
                [],
            )?;
        }

        // 迁移：ai_models.supports_vision。旧库没有该列时补上，默认 0；
        // 用户随后可在 AI 配置中按模型实际能力开启。幂等，重复启动不会报错。
        let has_supports_vision = {
            let mut stmt = conn.prepare("PRAGMA table_info(ai_models)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut found = false;
            for name in rows {
                if name? == "supports_vision" {
                    found = true;
                    break;
                }
            }
            found
        };
        if !has_supports_vision {
            conn.execute(
                "ALTER TABLE ai_models ADD COLUMN supports_vision INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }

        // 迁移：audit_logs.source。旧库没有该列时补上，并按 permission_mode 回填历史来源，
        // 使 UI 的来源标签对历史记录同样生效。幂等，重复启动不会报错。
        let has_audit_source = {
            let mut stmt = conn.prepare("PRAGMA table_info(audit_logs)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut found = false;
            for name in rows {
                if name? == "source" {
                    found = true;
                    break;
                }
            }
            found
        };
        if !has_audit_source {
            conn.execute(
                "ALTER TABLE audit_logs ADD COLUMN source TEXT NOT NULL DEFAULT 'agent'",
                [],
            )?;
            conn.execute(
                "UPDATE audit_logs SET source = CASE
                     WHEN permission_mode = 'guard' THEN 'guard'
                     WHEN permission_mode = 'mcp' THEN 'mcp'
                     WHEN permission_mode = 'remediation' THEN 'remediation'
                     ELSE 'agent' END",
                [],
            )?;
        }

        // 迁移：inspection_reports 的值守字段。旧库补列并把历史报告一律视为手动触发，
        // 使分级静默只作用于新产生的值守巡检，不改变历史记录的展示。幂等。
        if !has_column(&conn, "inspection_reports", "webhook_sent")? {
            conn.execute(
                "ALTER TABLE inspection_reports ADD COLUMN webhook_sent INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !has_column(&conn, "inspection_reports", "source")? {
            conn.execute(
                "ALTER TABLE inspection_reports ADD COLUMN source TEXT NOT NULL DEFAULT 'manual'",
                [],
            )?;
        }
        if !has_column(&conn, "inspection_reports", "notify_skip")? {
            conn.execute(
                "ALTER TABLE inspection_reports ADD COLUMN notify_skip TEXT",
                [],
            )?;
        }

        // 首次建库时写入终端防护预置规则（含删除后重启不重复恢复的标记）
        let seeded: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key='terminal_rules_seeded'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if seeded.is_none() {
            for (i, p) in crate::guard::PRESET_TERMINAL_RULES.iter().enumerate() {
                conn.execute(
                    "INSERT INTO terminal_rules (id, pattern, enabled, builtin, created_at)
                     VALUES (?1, ?2, 1, 1, ?3)",
                    params![format!("builtin-{i}"), p, now()],
                )?;
            }
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('terminal_rules_seeded', '1')
                 ON CONFLICT(key) DO UPDATE SET value='1'",
                [],
            )?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn list(&self) -> rusqlite::Result<Vec<Host>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, address, port, username, auth_type, key_path, notes, created_at
             FROM hosts ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_host)?;
        rows.collect()
    }

    pub fn get_host(&self, id: &str) -> rusqlite::Result<Option<Host>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, name, address, port, username, auth_type, key_path, notes, created_at
             FROM hosts WHERE id=?1",
            params![id],
            row_to_host,
        )
        .optional()
    }

    pub fn insert(&self, host: &Host) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO hosts (id, name, address, port, username, auth_type, key_path, notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                host.id,
                host.name,
                host.address,
                host.port as i64,
                host.username,
                host.auth_type.as_str(),
                host.key_path,
                host.notes,
                host.created_at as i64,
            ],
        )?;
        Ok(())
    }

    pub fn update(&self, host: &Host) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE hosts SET name=?2, address=?3, port=?4, username=?5, auth_type=?6,
                    key_path=?7, notes=?8
             WHERE id=?1",
            params![
                host.id,
                host.name,
                host.address,
                host.port as i64,
                host.username,
                host.auth_type.as_str(),
                host.key_path,
                host.notes,
            ],
        )?;
        Ok(())
    }

    // ---------- AI 配置 ----------

    pub fn list_ai_providers(&self) -> rusqlite::Result<Vec<AiProvider>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, base_url, protocol, enabled, created_at
             FROM ai_providers ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_ai)?;
        let mut providers: Vec<AiProvider> = rows.collect::<rusqlite::Result<_>>()?;
        for provider in &mut providers {
            provider.models = self.models_of(&conn, &provider.id)?;
        }
        Ok(providers)
    }

    fn models_of(&self, conn: &Connection, provider_id: &str) -> rusqlite::Result<Vec<AiModel>> {
        let mut stmt = conn.prepare(
            "SELECT id, label, model, is_active, context_window, supports_vision FROM ai_models
             WHERE provider_id=?1 ORDER BY sort, rowid",
        )?;
        let rows = stmt.query_map(params![provider_id], row_to_ai_model)?;
        rows.collect()
    }

    pub fn get_ai_provider(&self, id: &str) -> rusqlite::Result<Option<AiProvider>> {
        let conn = self.conn.lock().unwrap();
        let mut provider = conn
            .query_row(
                "SELECT id, name, base_url, protocol, enabled, created_at
                 FROM ai_providers WHERE id=?1",
                params![id],
                row_to_ai,
            )
            .optional()?;
        if let Some(p) = provider.as_mut() {
            p.models = self.models_of(&conn, &p.id)?;
        }
        Ok(provider)
    }

    pub fn set_active_ai_model(&self, provider_id: &str, model_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE ai_models SET is_active=0 WHERE provider_id=?1",
            params![provider_id],
        )?;
        conn.execute(
            "UPDATE ai_models SET is_active=1 WHERE id=?1 AND provider_id=?2",
            params![model_id, provider_id],
        )?;
        Ok(())
    }

    pub fn delete_ai_provider(&self, id: &str) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM ai_models WHERE provider_id=?1", params![id])?;
        tx.execute("DELETE FROM ai_providers WHERE id=?1", params![id])?;
        tx.commit()
    }

    /// 原子保存 AI 提供方及其模型列表：
    /// 可选禁用其他提供方，随后 upsert 提供方 + 全量替换模型，中间失败整体回滚。
    pub fn save_ai_provider_tx(
        &self,
        provider: &AiProvider,
        models: &[AiModel],
        disable_others: bool,
    ) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if disable_others {
            tx.execute("UPDATE ai_providers SET enabled=0", [])?;
        }
        tx.execute(
            "INSERT INTO ai_providers (id, name, base_url, protocol, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               name=excluded.name, base_url=excluded.base_url,
               protocol=excluded.protocol, enabled=excluded.enabled",
            params![
                provider.id,
                provider.name,
                provider.base_url,
                provider.protocol,
                provider.enabled as i64,
                provider.created_at as i64,
            ],
        )?;
        tx.execute(
            "DELETE FROM ai_models WHERE provider_id=?1",
            params![provider.id],
        )?;
        for (idx, m) in models.iter().enumerate() {
            tx.execute(
                "INSERT INTO ai_models (id, provider_id, label, model, is_active, context_window, supports_vision, sort)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    m.id,
                    provider.id,
                    m.label,
                    m.model,
                    m.is_active as i64,
                    m.context_window as i64,
                    m.supports_vision as i64,
                    idx as i64,
                ],
            )?;
        }
        tx.commit()
    }

    /// 原子切换启用提供方（禁用全部 + 启用目标）。
    pub fn activate_ai_provider_tx(&self, provider_id: &str) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("UPDATE ai_providers SET enabled=0", [])?;
        tx.execute(
            "UPDATE ai_providers SET enabled=1 WHERE id=?1",
            params![provider_id],
        )?;
        tx.commit()
    }

    pub fn list_ai_rules(&self) -> rusqlite::Result<Vec<AiRule>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, pattern, enabled, created_at FROM ai_rules
             WHERE enabled=1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_ai_rule)?;
        rows.collect()
    }

    pub fn insert_ai_rule(&self, rule: &AiRule) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO ai_rules (id, pattern, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                rule.id,
                rule.pattern,
                rule.enabled as i64,
                rule.created_at as i64
            ],
        )?;
        Ok(())
    }

    pub fn delete_ai_rule(&self, id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM ai_rules WHERE id=?1", params![id])?;
        Ok(())
    }

    pub fn insert_audit_log(&self, log: &AuditLog) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO audit_logs (id, ts, session_id, host_id, host_label, tool_name, source,
                                     summary, permission_mode, approval, status, result, duration_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                log.id,
                log.ts as i64,
                log.session_id.map(|v| v as i64),
                log.host_id,
                log.host_label,
                log.tool_name,
                log.source,
                log.summary,
                log.permission_mode,
                log.approval,
                log.status,
                log.result,
                log.duration_ms.map(|v| v as i64),
            ],
        )?;
        // 启动时清理一次之外，长期运行的实例每天再清理一次 365 天前的审计，
        // 防止数据库随持续使用无限增长。
        static LAST_AUDIT_PRUNE: AtomicU64 = AtomicU64::new(0);
        let current = now();
        let last = LAST_AUDIT_PRUNE.load(Ordering::Relaxed);
        if current.saturating_sub(last) > 24 * 3600
            && LAST_AUDIT_PRUNE
                .compare_exchange(last, current, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            let _ = conn.execute(
                "DELETE FROM audit_logs WHERE ts < ?1",
                params![current.saturating_sub(365 * 24 * 3600) as i64],
            );
        }
        Ok(())
    }

    pub fn list_audit_logs(&self, limit: u32) -> rusqlite::Result<Vec<AuditLog>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, ts, session_id, host_id, host_label, tool_name, source, summary,
                    permission_mode, approval, status, result, duration_ms
             FROM audit_logs ORDER BY ts DESC, rowid DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], row_to_audit)?;
        rows.collect()
    }

    pub fn get_alert_settings(&self) -> rusqlite::Result<AlertSettings> {
        let conn = self.conn.lock().unwrap();
        let value: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key='alert_settings'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match value {
            Some(v) => serde_json::from_str(&v)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e))),
            None => Ok(AlertSettings::default()),
        }
    }

    pub fn save_alert_settings(&self, settings: &AlertSettings) -> rusqlite::Result<()> {
        let value = serde_json::to_string(settings)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.set_setting("alert_settings", &value)
    }

    pub fn get_guard_settings(&self) -> rusqlite::Result<GuardSettings> {
        match self.get_setting("guard_settings")? {
            Some(v) => serde_json::from_str(&v)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e))),
            None => Ok(GuardSettings::default()),
        }
    }

    pub fn save_guard_settings(&self, settings: &GuardSettings) -> rusqlite::Result<()> {
        let value = serde_json::to_string(settings)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.set_setting("guard_settings", &value)
    }

    /// 该主机该规则最近一次值守事件的触发时间（冷却判定用）。
    pub fn last_guard_event(&self, host_id: &str, rule: &str) -> rusqlite::Result<Option<u64>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT created_at FROM guard_events
             WHERE host_id=?1 AND rule=?2 ORDER BY created_at DESC LIMIT 1",
            params![host_id, rule],
            |row| Ok(row.get::<_, i64>(0)? as u64),
        )
        .optional()
    }

    pub fn insert_guard_event(&self, event: &crate::models::GuardEventRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO guard_events (id, host_id, rule, severity, message, details, report_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                event.id,
                event.host_id,
                event.rule,
                event.severity,
                event.message,
                event.details,
                event.report_id,
                event.created_at as i64
            ],
        )?;
        Ok(())
    }

    /// 记录服务器端回传的事件；重复拉取同一事件不会重复入库。返回是否新插入。
    pub fn insert_server_guard_event(
        &self,
        event: &crate::models::ServerGuardEvent,
    ) -> rusqlite::Result<bool> {
        let conn = self.conn.lock().unwrap();
        let rows = conn.execute(
            "INSERT OR IGNORE INTO server_guard_events
                 (id, host_id, rule, severity, message, metrics, event_ts, fetched_at, report_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
            params![
                event.id,
                event.host_id,
                event.rule,
                event.severity,
                event.message,
                event.metrics,
                event.event_ts as i64,
                now() as i64
            ],
        )?;
        Ok(rows > 0)
    }

    /// 尚未做 AI 复盘的事件（按时间正序，避免旧事件被永久饿死）。
    pub fn pending_server_guard_events(
        &self,
        host_id: &str,
        limit: u32,
    ) -> rusqlite::Result<Vec<crate::models::ServerGuardEvent>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, host_id, rule, severity, message, metrics, event_ts
             FROM server_guard_events
             WHERE host_id=?1 AND report_id IS NULL
             ORDER BY event_ts ASC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![host_id, limit as i64], |row| {
            Ok(crate::models::ServerGuardEvent {
                id: row.get(0)?,
                host_id: row.get(1)?,
                rule: row.get(2)?,
                severity: row.get(3)?,
                message: row.get(4)?,
                metrics: row.get(5)?,
                event_ts: row.get::<_, i64>(6)? as u64,
            })
        })?;
        rows.collect()
    }

    pub fn set_server_guard_report(&self, id: &str, report_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE server_guard_events SET report_id=?2 WHERE id=?1",
            params![id, report_id],
        )?;
        Ok(())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=?2",
            params![key, value],
        )?;
        Ok(())
    }

    /// 通用 settings 读取：键不存在时返回 None。
    pub fn get_setting(&self, key: &str) -> rusqlite::Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
    }

    /// AI Agent 单条消息内允许的模型往返轮次上限（每批）。
    /// 达到后暂停并询问是否继续，用户可据此控制单次任务的自动化规模。
    pub fn get_ai_max_tool_rounds(&self) -> rusqlite::Result<u32> {
        let conn = self.conn.lock().unwrap();
        let value: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key='ai_max_tool_rounds'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|v| *v > 0)
            .unwrap_or_else(crate::models::default_max_tool_rounds))
    }

    pub fn set_ai_max_tool_rounds(&self, value: u32) -> rusqlite::Result<()> {
        self.set_setting("ai_max_tool_rounds", &value.to_string())
    }

    /// 手动巡检完成后的通知开关：默认关闭，开启后巡检报告仅通过邮件渠道发送。
    pub fn get_inspection_notify_enabled(&self) -> rusqlite::Result<bool> {
        Ok(self
            .get_setting("inspection_notify_enabled")?
            .as_deref()
            == Some("1"))
    }

    pub fn set_inspection_notify_enabled(&self, enabled: bool) -> rusqlite::Result<()> {
        self.set_setting("inspection_notify_enabled", if enabled { "1" } else { "0" })
    }

    /// 主机级巡检自定义要求：随提示词注入，后续每次巡检长期生效。
    pub fn get_inspection_requirements(&self, host_id: &str) -> rusqlite::Result<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT requirements FROM inspection_prefs WHERE host_id=?1",
            params![host_id],
            |row| row.get(0),
        )
        .optional()
        .map(|v| v.unwrap_or_default())
    }

    pub fn set_inspection_requirements(
        &self,
        host_id: &str,
        requirements: &str,
    ) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO inspection_prefs (host_id, requirements, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(host_id) DO UPDATE SET
                 requirements = excluded.requirements,
                 updated_at   = excluded.updated_at",
            params![host_id, requirements, now()],
        )?;
        Ok(())
    }

    pub fn get_mcp_service(&self) -> rusqlite::Result<McpService> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT enabled, host_ids, permission_mode, token, port, updated_at
                 FROM mcp_service WHERE id=1",
                [],
                |row| {
                    Ok(McpService {
                        enabled: row.get::<_, i64>(0)? != 0,
                        host_ids: serde_json::from_str(&row.get::<_, String>(1)?)
                            .unwrap_or_default(),
                        permission_mode: row
                            .get::<_, String>(2)?
                            .parse()
                            .unwrap_or(McpPermissionMode::Confirm),
                        token: row.get(3)?,
                        port: row.get(4)?,
                        updated_at: row.get::<_, i64>(5)? as u64,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or(McpService {
            enabled: false,
            host_ids: Vec::new(),
            permission_mode: McpPermissionMode::Confirm,
            token: None,
            port: None,
            updated_at: 0,
        }))
    }

    pub fn save_mcp_service(&self, s: &McpService) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO mcp_service (id, enabled, host_ids, permission_mode, token, port, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               enabled=?1, host_ids=?2, permission_mode=?3, token=?4, port=?5, updated_at=?6",
            params![
                s.enabled as i64,
                serde_json::to_string(&s.host_ids).unwrap_or_else(|_| "[]".to_string()),
                s.permission_mode.as_str(),
                s.token,
                s.port.map(|p| p as i64),
                s.updated_at as i64,
            ],
        )?;
        Ok(())
    }

    pub fn list_mcp_rules(&self) -> rusqlite::Result<Vec<McpRule>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, pattern, enabled, created_at FROM mcp_rules
             WHERE enabled=1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_mcp_rule)?;
        rows.collect()
    }

    pub fn insert_mcp_rule(&self, rule: &McpRule) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO mcp_rules (id, pattern, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                rule.id,
                rule.pattern,
                rule.enabled as i64,
                rule.created_at as i64
            ],
        )?;
        Ok(())
    }

    pub fn delete_mcp_rule(&self, id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM mcp_rules WHERE id=?1", params![id])?;
        Ok(())
    }

    // ---------- 终端危险命令拦截规则 ----------

    pub fn list_terminal_rules(&self) -> rusqlite::Result<Vec<TerminalRule>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, pattern, enabled, builtin, created_at FROM terminal_rules
             ORDER BY builtin DESC, created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_terminal_rule)?;
        rows.collect()
    }

    pub fn insert_terminal_rule(&self, rule: &TerminalRule) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO terminal_rules (id, pattern, enabled, builtin, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                rule.id,
                rule.pattern,
                rule.enabled as i64,
                rule.builtin as i64,
                rule.created_at as i64,
            ],
        )?;
        Ok(())
    }

    pub fn delete_terminal_rule(&self, id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM terminal_rules WHERE id=?1", params![id])?;
        Ok(())
    }

    /// 删除全部预置规则并按当前预置清单重新写入（自定义规则保留）。
    pub fn reset_terminal_rules(&self) -> rusqlite::Result<Vec<TerminalRule>> {
        {
            let conn = self.conn.lock().unwrap();
            conn.execute("DELETE FROM terminal_rules WHERE builtin=1", [])?;
            for (i, p) in crate::guard::PRESET_TERMINAL_RULES.iter().enumerate() {
                conn.execute(
                    "INSERT INTO terminal_rules (id, pattern, enabled, builtin, created_at)
                     VALUES (?1, ?2, 1, 1, ?3)",
                    params![format!("builtin-{i}"), p, now()],
                )?;
            }
        }
        self.list_terminal_rules()
    }

    pub fn get_terminal_guard_settings(&self) -> rusqlite::Result<TerminalGuardSettings> {
        let conn = self.conn.lock().unwrap();
        let value: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key='terminal_guard_settings'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match value {
            Some(v) => serde_json::from_str(&v)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e))),
            None => Ok(TerminalGuardSettings::default()),
        }
    }

    pub fn save_terminal_guard_settings(
        &self,
        settings: &TerminalGuardSettings,
    ) -> rusqlite::Result<()> {
        let value = serde_json::to_string(settings)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.set_setting("terminal_guard_settings", &value)
    }

    /// 保存加密后的凭据（主机密码 / AI API Key 等）。
    pub fn set_credential(
        &self,
        owner_id: &str,
        kind: &str,
        secret_enc: &str,
    ) -> rusqlite::Result<()> {
        self.conn.lock().unwrap().execute(
            "INSERT INTO credentials (owner_id, kind, secret_enc, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(owner_id, kind) DO UPDATE SET secret_enc = ?3, updated_at = ?4",
            params![owner_id, kind, secret_enc, now()],
        )?;
        Ok(())
    }

    pub fn get_credential(&self, owner_id: &str, kind: &str) -> rusqlite::Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT secret_enc FROM credentials WHERE owner_id = ?1 AND kind = ?2",
            params![owner_id, kind],
            |row| row.get(0),
        )
        .optional()
    }

    pub fn delete_credential(&self, owner_id: &str, kind: &str) -> rusqlite::Result<()> {
        self.conn.lock().unwrap().execute(
            "DELETE FROM credentials WHERE owner_id = ?1 AND kind = ?2",
            params![owner_id, kind],
        )?;
        Ok(())
    }

    pub fn insert_inspection_report(&self, report: &InspectionReport) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO inspection_reports (
                 id, host_id, host_label, provider_id, provider_name, model, status,
                 risk_level, summary, markdown, html, email_sent, webhook_sent, source, notify_skip, error,
                 created_at, finished_at, duration_ms
             ) VALUES (
                 ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19
             )",
            params![
                report.id,
                report.host_id,
                report.host_label,
                report.provider_id,
                report.provider_name,
                report.model,
                report.status,
                report.risk_level,
                report.summary,
                report.markdown,
                report.html,
                report.email_sent as i64,
                report.webhook_sent as i64,
                report.source,
                report.notify_skip,
                report.error,
                report.created_at as i64,
                report.finished_at.map(|v| v as i64),
                report.duration_ms.map(|v| v as i64),
            ],
        )?;
        Ok(())
    }

    pub fn update_inspection_report(&self, report: &InspectionReport) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE inspection_reports SET
                status=?2, risk_level=?3, summary=?4, markdown=?5, html=?6,
                email_sent=?7, webhook_sent=?8, notify_skip=?9, error=?10,
                finished_at=?11, duration_ms=?12
             WHERE id=?1",
            params![
                report.id,
                report.status,
                report.risk_level,
                report.summary,
                report.markdown,
                report.html,
                report.email_sent as i64,
                report.webhook_sent as i64,
                report.notify_skip,
                report.error,
                report.finished_at.map(|v| v as i64),
                report.duration_ms.map(|v| v as i64),
            ],
        )?;
        Ok(())
    }

    pub fn get_inspection_report(&self, id: &str) -> rusqlite::Result<Option<InspectionReport>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, host_id, host_label, provider_id, provider_name, model, status,
                    risk_level, summary, markdown, html, email_sent, webhook_sent, source, notify_skip, error,
                    created_at, finished_at, duration_ms
             FROM inspection_reports WHERE id=?1",
            params![id],
            row_to_inspection_report,
        )
        .optional()
    }

    pub fn list_inspection_reports(
        &self,
        host_id: Option<&str>,
        limit: u32,
    ) -> rusqlite::Result<Vec<InspectionReport>> {
        let conn = self.conn.lock().unwrap();
        let rows = match host_id {
            Some(host_id) => {
                let mut stmt = conn.prepare(
                    "SELECT id, host_id, host_label, provider_id, provider_name, model, status,
                            risk_level, summary, markdown, html, email_sent, webhook_sent, source, notify_skip, error,
                            created_at, finished_at, duration_ms
                     FROM inspection_reports WHERE host_id=?1
                     ORDER BY created_at DESC, rowid DESC LIMIT ?2",
                )?;
                let rows = stmt
                    .query_map(params![host_id, limit as i64], row_to_inspection_report)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT id, host_id, host_label, provider_id, provider_name, model, status,
                            risk_level, summary, markdown, html, email_sent, webhook_sent, source, notify_skip, error,
                            created_at, finished_at, duration_ms
                     FROM inspection_reports ORDER BY created_at DESC, rowid DESC LIMIT ?1",
                )?;
                let rows = stmt
                    .query_map(params![limit as i64], row_to_inspection_report)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            }
        };
        Ok(rows)
    }

    pub fn delete_inspection_report(&self, id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM inspection_reports WHERE id=?1", params![id])?;
        Ok(())
    }

    pub fn upsert_remediation(&self, remediation: &Remediation) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        let steps_json = serde_json::to_string(&remediation.steps)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        conn.execute(
            "INSERT INTO remediations (
                 id, report_id, host_id, host_label, provider_id, provider_name, model,
                 intervention, plan_markdown, steps_json, status, error,
                 created_at, started_at, finished_at, duration_ms
             ) VALUES (
                 ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16
             )
             ON CONFLICT(report_id) DO UPDATE SET
                 host_id=excluded.host_id,
                 host_label=excluded.host_label,
                 provider_id=excluded.provider_id,
                 provider_name=excluded.provider_name,
                 model=excluded.model,
                 intervention=excluded.intervention,
                 plan_markdown=excluded.plan_markdown,
                 steps_json=excluded.steps_json,
                 status=excluded.status,
                 error=excluded.error,
                 started_at=excluded.started_at,
                 finished_at=excluded.finished_at,
                 duration_ms=excluded.duration_ms",
            params![
                remediation.id,
                remediation.report_id,
                remediation.host_id,
                remediation.host_label,
                remediation.provider_id,
                remediation.provider_name,
                remediation.model,
                remediation.intervention,
                remediation.plan_markdown,
                steps_json,
                remediation.status,
                remediation.error,
                remediation.created_at as i64,
                remediation.started_at.map(|v| v as i64),
                remediation.finished_at.map(|v| v as i64),
                remediation.duration_ms.map(|v| v as i64),
            ],
        )?;
        Ok(())
    }

    /// 原子地把整改任务从可执行状态切到 executing。
    /// `retry = false` 只允许 plan_ready；`retry = true` 允许 failed/cancelled。
    /// 返回 false 表示状态已被其它调用改变（例如双击/并发执行），调用方应拒绝。
    pub fn begin_remediation_execution(
        &self,
        remediation: &Remediation,
        retry: bool,
    ) -> rusqlite::Result<bool> {
        let conn = self.conn.lock().unwrap();
        let steps_json = serde_json::to_string(&remediation.steps)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        let status_clause = if retry {
            "status IN ('failed', 'cancelled')"
        } else {
            "status = 'plan_ready'"
        };
        let sql = format!(
            "UPDATE remediations SET steps_json=?2, status='executing', error=NULL,
                 started_at=?3, finished_at=NULL, duration_ms=NULL
             WHERE id=?1 AND {status_clause}"
        );
        let rows = conn.execute(
            &sql,
            params![
                remediation.id,
                steps_json,
                remediation.started_at.map(|v| v as i64),
            ],
        )?;
        Ok(rows == 1)
    }

    pub fn update_remediation(&self, remediation: &Remediation) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        let steps_json = serde_json::to_string(&remediation.steps)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        conn.execute(
            "UPDATE remediations SET
                 plan_markdown=?2, steps_json=?3, status=?4, error=?5,
                 started_at=?6, finished_at=?7, duration_ms=?8
             WHERE id=?1",
            params![
                remediation.id,
                remediation.plan_markdown,
                steps_json,
                remediation.status,
                remediation.error,
                remediation.started_at.map(|v| v as i64),
                remediation.finished_at.map(|v| v as i64),
                remediation.duration_ms.map(|v| v as i64),
            ],
        )?;
        Ok(())
    }

    pub fn get_remediation(&self, id: &str) -> rusqlite::Result<Option<Remediation>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, report_id, host_id, host_label, provider_id, provider_name, model,
                    intervention, plan_markdown, steps_json, status, error,
                    created_at, started_at, finished_at, duration_ms
             FROM remediations WHERE id=?1",
            params![id],
            row_to_remediation,
        )
        .optional()
    }

    pub fn get_remediation_by_report(
        &self,
        report_id: &str,
    ) -> rusqlite::Result<Option<Remediation>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, report_id, host_id, host_label, provider_id, provider_name, model,
                    intervention, plan_markdown, steps_json, status, error,
                    created_at, started_at, finished_at, duration_ms
             FROM remediations WHERE report_id=?1",
            params![report_id],
            row_to_remediation,
        )
        .optional()
    }

    // ============ 主机历史指标 ============

    /// 插入一条主机指标快照。disks/top 以 JSON 形式存储。
    /// 同一主机 60 秒内已有更新的记录时跳过写入，避免监控面板 5 秒轮询把
    /// host_metrics 记录得过于密集（历史趋势按天/小时分析，不需要秒级粒度）。
    pub fn insert_metric(&self, metric: NewMetric<'_>) -> rusqlite::Result<()> {
        const MIN_INTERVAL_SECS: i64 = 60;
        let conn = self.conn.lock().unwrap();
        let latest_ts: Option<i64> = conn
            .query_row(
                "SELECT ts FROM host_metrics WHERE host_id = ?1 ORDER BY ts DESC LIMIT 1",
                params![metric.host_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(latest) = latest_ts {
            if (metric.ts as i64) - latest < MIN_INTERVAL_SECS {
                return Ok(());
            }
        }
        conn.execute(
            "INSERT INTO host_metrics (
                host_id, ts, cpu_percent, load1, mem_total_mb, mem_used_mb,
                mem_percent, disks_json, top_json, source
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                metric.host_id,
                metric.ts as i64,
                metric.cpu_percent,
                metric.load1,
                metric.mem_total_mb as i64,
                metric.mem_used_mb as i64,
                metric.mem_percent,
                metric.disks_json,
                metric.top_json,
                metric.source,
            ],
        )?;
        Ok(())
    }

    /// 查询指定主机在 since_ts 之后的指标记录（按时间升序），最多 limit 条。
    /// 窗口内样本数超过 limit 时，保留的是**最新**的 limit 条（而非最早的），
    /// 否则监控密集时段会导致查到的“最新值”其实是窗口内最早的数据，趋势/外推失真。
    pub fn list_metrics(
        &self,
        host_id: &str,
        since_ts: u64,
        limit: u32,
    ) -> rusqlite::Result<Vec<HostMetric>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, host_id, ts, cpu_percent, load1, mem_total_mb, mem_used_mb,
                    mem_percent, disks_json, top_json, source
             FROM host_metrics
             WHERE host_id = ?1 AND ts >= ?2
             ORDER BY ts DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![host_id, since_ts as i64, limit as i64],
            metric_from_row,
        )?;
        let mut rows: Vec<HostMetric> = rows.collect::<rusqlite::Result<_>>()?;
        rows.reverse();
        Ok(rows)
    }

    /// 删除 before_ts 之前的所有指标记录，返回删除行数。
    pub fn prune_metrics(&self, before_ts: u64) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM host_metrics WHERE ts < ?1",
            params![before_ts as i64],
        )
    }

    /// 统计指定主机的指标记录数（供前端显示数据量）。
    #[allow(dead_code)]
    pub fn metric_count(&self, host_id: &str) -> rusqlite::Result<u64> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM host_metrics WHERE host_id = ?1",
            params![host_id],
            |row| row.get(0),
        )?;
        Ok(count as u64)
    }

    /// 删除主机及其全部关联数据（指标 / 审计 / 巡检报告 / 整改记录）。
    /// 各表无外键约束，需在应用层级联清理，避免孤儿行。
    pub fn delete_host_cascade(&self, host_id: &str) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM hosts WHERE id=?1", params![host_id])?;
        tx.execute(
            "DELETE FROM host_metrics WHERE host_id=?1",
            params![host_id],
        )?;
        // 审计日志不随主机删除：host_label 已保存快照，保留审计链比“删干净”
        // 更重要；需要清理时用户可在审计面板显式清空。
        tx.execute(
            "DELETE FROM inspection_reports WHERE host_id=?1",
            params![host_id],
        )?;
        tx.execute(
            "DELETE FROM remediations WHERE host_id=?1",
            params![host_id],
        )?;
        tx.execute(
            "DELETE FROM inspection_prefs WHERE host_id=?1",
            params![host_id],
        )?;
        tx.execute(
            "DELETE FROM ai_conversations WHERE host_id=?1",
            params![host_id],
        )?;
        tx.commit()
    }

    /// 删除 before_ts 之前的审计日志，返回删除行数（控制库体积）。
    pub fn prune_audit_logs(&self, before_ts: u64) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM audit_logs WHERE ts < ?1",
            params![before_ts as i64],
        )
    }

    /// 清空全部审计日志，返回删除行数（用户手动清理）。
    pub fn clear_audit_logs(&self) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM audit_logs", [])
    }

    /// 启动时把上次异常退出遗留的「运行中」任务标记为已取消。
    pub fn mark_stale_running_cancelled(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE inspection_reports SET status='cancelled'
             WHERE status='running' OR status='collect' OR status='analyze' OR status='exec' OR status='render' OR status='email'",
            [],
        )?;
        conn.execute(
            "UPDATE remediations SET status='cancelled'
             WHERE status='planning' OR status='executing'",
            [],
        )?;
        Ok(())
    }

    // ---------- AI 对话持久化 ----------

    /// 某主机的对话摘要列表（按最近更新倒序，不读取完整历史正文）。
    pub fn list_ai_conversation_summaries(
        &self,
        host_id: &str,
    ) -> rusqlite::Result<Vec<AiConversationSummaryRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, title, created_at, updated_at,
                    (history_json IS NOT NULL AND history_json NOT IN ('', '[]'))
             FROM ai_conversations WHERE host_id=?1
             ORDER BY updated_at DESC, created_at DESC",
        )?;
        let rows = stmt.query_map(params![host_id], |row| {
            Ok(AiConversationSummaryRow {
                id: row.get(0)?,
                title: row.get(1)?,
                created_at: row.get::<_, i64>(2)?.max(0) as u64,
                updated_at: row.get::<_, i64>(3)?.max(0) as u64,
                has_messages: row.get::<_, i64>(4)? != 0,
            })
        })?;
        rows.collect()
    }

    /// 读取单个对话的完整记录。
    pub fn get_ai_conversation(&self, id: &str) -> rusqlite::Result<Option<AiConversationRecord>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, host_id, title, history_json, plan_json, memory_json, created_at, updated_at
             FROM ai_conversations WHERE id=?1",
            params![id],
            |row| {
                Ok(AiConversationRecord {
                    id: row.get(0)?,
                    host_id: row.get(1)?,
                    title: row.get(2)?,
                    history_json: row.get(3)?,
                    plan_json: row.get(4)?,
                    memory_json: row.get(5)?,
                    created_at: row.get::<_, i64>(6)?.max(0) as u64,
                    updated_at: row.get::<_, i64>(7)?.max(0) as u64,
                })
            },
        )
        .optional()
    }

    /// 新增或整行更新对话记录。
    pub fn save_ai_conversation(&self, rec: &AiConversationRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO ai_conversations (id, host_id, title, history_json, plan_json, memory_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               title=excluded.title,
               history_json=excluded.history_json,
               plan_json=excluded.plan_json,
               memory_json=excluded.memory_json,
               updated_at=excluded.updated_at",
            params![
                rec.id,
                rec.host_id,
                rec.title,
                rec.history_json,
                rec.plan_json,
                rec.memory_json,
                rec.created_at as i64,
                rec.updated_at as i64,
            ],
        )?;
        Ok(())
    }

    /// 仅更新任务台账与更新时间（台账更新频繁于整段历史落库，避免重复序列化大历史）。
    pub fn update_ai_conversation_plan(
        &self,
        id: &str,
        plan_json: Option<&str>,
        updated_at: u64,
    ) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE ai_conversations SET plan_json=?2, updated_at=?3 WHERE id=?1",
            params![id, plan_json, updated_at as i64],
        )?;
        Ok(())
    }

    /// 删除指定主机下的单个对话。
    pub fn delete_ai_conversation(&self, host_id: &str, id: &str) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM ai_conversations WHERE id=?1 AND host_id=?2",
            params![id, host_id],
        )
    }

    /// 删除某主机的全部对话（主机连接信息变更时清空旧服务器的历史）。
    pub fn delete_ai_conversations_for_host(&self, host_id: &str) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM ai_conversations WHERE host_id=?1",
            params![host_id],
        )
    }

    /// 启动时清理从未发过消息的空对话（切换/新建后未发送就退出的残留行）。
    pub fn prune_empty_ai_conversations(&self) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM ai_conversations
             WHERE history_json IS NULL OR history_json IN ('', '[]')",
            [],
        )
    }
}

/// 判断某表是否已有指定列，用于幂等的 ADD COLUMN 迁移。
fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn row_to_host(row: &Row<'_>) -> rusqlite::Result<Host> {
    Ok(Host {
        id: row.get(0)?,
        name: row.get(1)?,
        address: row.get(2)?,
        port: row.get::<_, i64>(3)? as u16,
        username: row.get(4)?,
        auth_type: row.get::<_, String>(5)?.parse().unwrap_or(AuthType::Key),
        key_path: row.get(6)?,
        notes: row.get(7)?,
        created_at: row.get::<_, i64>(8)? as u64,
    })
}

fn row_to_ai(row: &Row<'_>) -> rusqlite::Result<AiProvider> {
    Ok(AiProvider {
        id: row.get(0)?,
        name: row.get(1)?,
        base_url: row.get(2)?,
        protocol: row.get(3)?,
        enabled: row.get::<_, i64>(4)? != 0,
        created_at: row.get::<_, i64>(5)? as u64,
        models: Vec::new(),
    })
}

fn row_to_ai_model(row: &Row<'_>) -> rusqlite::Result<AiModel> {
    Ok(AiModel {
        id: row.get(0)?,
        label: row.get(1)?,
        model: row.get(2)?,
        is_active: row.get::<_, i64>(3)? != 0,
        context_window: row.get::<_, i64>(4)?.max(1) as u32,
        supports_vision: row.get::<_, i64>(5)? != 0,
    })
}

fn row_to_ai_rule(row: &Row<'_>) -> rusqlite::Result<AiRule> {
    Ok(AiRule {
        id: row.get(0)?,
        pattern: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        created_at: row.get::<_, i64>(3)? as u64,
    })
}

fn row_to_mcp_rule(row: &Row<'_>) -> rusqlite::Result<McpRule> {
    Ok(McpRule {
        id: row.get(0)?,
        pattern: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        created_at: row.get::<_, i64>(3)? as u64,
    })
}

fn row_to_terminal_rule(row: &Row<'_>) -> rusqlite::Result<TerminalRule> {
    Ok(TerminalRule {
        id: row.get(0)?,
        pattern: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        builtin: row.get::<_, i64>(3)? != 0,
        created_at: row.get::<_, i64>(4)? as u64,
    })
}

fn row_to_audit(row: &Row<'_>) -> rusqlite::Result<AuditLog> {
    Ok(AuditLog {
        id: row.get(0)?,
        ts: row.get::<_, i64>(1)? as u64,
        session_id: row.get::<_, Option<i64>>(2)?.map(|v| v as u32),
        host_id: row.get(3)?,
        host_label: row.get(4)?,
        tool_name: row.get(5)?,
        source: row.get(6)?,
        summary: row.get(7)?,
        permission_mode: row.get(8)?,
        approval: row.get(9)?,
        status: row.get(10)?,
        result: row.get(11)?,
        duration_ms: row.get::<_, Option<i64>>(12)?.map(|v| v as u64),
    })
}

fn row_to_inspection_report(row: &Row<'_>) -> rusqlite::Result<InspectionReport> {
    Ok(InspectionReport {
        id: row.get(0)?,
        host_id: row.get(1)?,
        host_label: row.get(2)?,
        provider_id: row.get(3)?,
        provider_name: row.get(4)?,
        model: row.get(5)?,
        status: row.get(6)?,
        risk_level: row.get(7)?,
        summary: row.get(8)?,
        markdown: row.get(9)?,
        html: row.get(10)?,
        email_sent: row.get::<_, i64>(11)? != 0,
        webhook_sent: row.get::<_, i64>(12)? != 0,
        source: row.get(13)?,
        notify_skip: row.get(14)?,
        error: row.get(15)?,
        created_at: row.get::<_, i64>(16)? as u64,
        finished_at: row.get::<_, Option<i64>>(17)?.map(|v| v as u64),
        duration_ms: row.get::<_, Option<i64>>(18)?.map(|v| v as u64),
    })
}

fn row_to_remediation(row: &Row<'_>) -> rusqlite::Result<Remediation> {
    let steps_json: String = row.get(9)?;
    let steps = serde_json::from_str(&steps_json).unwrap_or_default();
    Ok(Remediation {
        id: row.get(0)?,
        report_id: row.get(1)?,
        host_id: row.get(2)?,
        host_label: row.get(3)?,
        provider_id: row.get(4)?,
        provider_name: row.get(5)?,
        model: row.get(6)?,
        intervention: row.get(7)?,
        plan_markdown: row.get(8)?,
        steps,
        status: row.get(10)?,
        error: row.get(11)?,
        created_at: row.get::<_, i64>(12)? as u64,
        started_at: row.get::<_, Option<i64>>(13)?.map(|v| v as u64),
        finished_at: row.get::<_, Option<i64>>(14)?.map(|v| v as u64),
        duration_ms: row.get::<_, Option<i64>>(15)?.map(|v| v as u64),
    })
}

fn metric_from_row(row: &Row<'_>) -> rusqlite::Result<HostMetric> {
    let disks_json: String = row.get(8)?;
    let top_json: String = row.get(9)?;
    let disks: Vec<MetricDisk> = serde_json::from_str(&disks_json).unwrap_or_default();
    let top: Vec<MetricTop> = serde_json::from_str(&top_json).unwrap_or_default();
    Ok(HostMetric {
        id: row.get(0)?,
        host_id: row.get(1)?,
        ts: row.get::<_, i64>(2)? as u64,
        cpu_percent: row.get(3)?,
        load1: row.get(4)?,
        mem_total_mb: row.get::<_, i64>(5)? as u64,
        mem_used_mb: row.get::<_, i64>(6)? as u64,
        mem_percent: row.get(7)?,
        disks,
        top,
        source: row.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_window_migration_and_roundtrip() {
        let path =
            std::env::temp_dir().join(format!("buffterm-db-test-{}.sqlite", uuid::Uuid::new_v4()));
        {
            let db = Db::open(&path).unwrap();
            let provider = AiProvider {
                id: "provider-1".to_string(),
                name: "测试平台".to_string(),
                base_url: "http://localhost:11434/v1".to_string(),
                protocol: "openai-compatible".to_string(),
                enabled: true,
                created_at: 1,
                models: Vec::new(),
            };
            let models = vec![AiModel {
                id: "model-1".to_string(),
                label: "测试模型".to_string(),
                model: "test-model".to_string(),
                is_active: true,
                context_window: 200_000,
                supports_vision: true,
            }];
            db.save_ai_provider_tx(&provider, &models, false).unwrap();
        }

        // 再次打开：迁移幂等，context_window / supports_vision 都能读回。
        let db = Db::open(&path).unwrap();
        let providers = db.list_ai_providers().unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].models[0].context_window, 200_000);
        assert!(providers[0].models[0].supports_vision);
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn audit_source_migration_backfills_and_roundtrips() {
        let path =
            std::env::temp_dir().join(format!("buffterm-audit-test-{}.sqlite", uuid::Uuid::new_v4()));
        // 构造旧库：audit_logs 无 source 列，写入一条终端防护记录
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE audit_logs (
                     id              TEXT PRIMARY KEY,
                     ts              INTEGER NOT NULL,
                     session_id      INTEGER,
                     host_id         TEXT NOT NULL,
                     host_label      TEXT NOT NULL,
                     tool_name       TEXT NOT NULL,
                     summary         TEXT NOT NULL,
                     permission_mode TEXT NOT NULL,
                     approval        TEXT NOT NULL,
                     status          TEXT NOT NULL,
                     result          TEXT,
                     duration_ms     INTEGER
                 );
                 INSERT INTO audit_logs (id, ts, session_id, host_id, host_label, tool_name,
                                         summary, permission_mode, approval, status, result, duration_ms)
                 VALUES ('legacy', 1800000000, 1, 'h1', '主机 (1.2.3.4)', 'terminal_command',
                         'rm -rf /', 'guard', 'denied', 'ok', NULL, NULL);",
            )
            .unwrap();
        }

        // 打开后应完成迁移，并按 permission_mode 回填 source
        let db = Db::open(&path).unwrap();
        let logs = db.list_audit_logs(10).unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].source, "guard");

        // 新写入的记录按显式 source 落库并可读回
        db.insert_audit_log(&AuditLog {
            id: "new".to_string(),
            ts: 1800000001,
            session_id: None,
            host_id: "h1".to_string(),
            host_label: "主机 (1.2.3.4)".to_string(),
            tool_name: "exec_command".to_string(),
            source: "mcp".to_string(),
            summary: "uptime".to_string(),
            permission_mode: "mcp".to_string(),
            approval: "auto".to_string(),
            status: "executed".to_string(),
            result: None,
            duration_ms: Some(5),
        })
        .unwrap();
        let logs = db.list_audit_logs(10).unwrap();
        assert_eq!(logs[0].source, "mcp");
        assert_eq!(logs[0].duration_ms, Some(5));

        // 清空审计：返回删除行数并清空列表
        assert_eq!(db.clear_audit_logs().unwrap(), 2);
        assert!(db.list_audit_logs(10).unwrap().is_empty());
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn max_tool_rounds_setting_roundtrip() {
        let path = std::env::temp_dir()
            .join(format!("buffterm-rounds-test-{}.sqlite", uuid::Uuid::new_v4()));
        {
            let db = Db::open(&path).unwrap();
            assert_eq!(
                db.get_ai_max_tool_rounds().unwrap(),
                crate::models::default_max_tool_rounds()
            );
            db.set_ai_max_tool_rounds(50).unwrap();
        }
        // 再次打开：设置持久化生效
        let db = Db::open(&path).unwrap();
        assert_eq!(db.get_ai_max_tool_rounds().unwrap(), 50);
        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}
