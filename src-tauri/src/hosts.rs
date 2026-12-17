use std::collections::HashSet;
use std::sync::Arc;
use crate::credentials;
use crate::ai::TestResult;
use crate::db::Db;
use crate::models::{AuthType, Host};
use crate::sshconfig;
use crate::util::now;
use serde::{Deserialize, Serialize};
use std::fs;
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Deserialize)]
pub struct HostInput {
    pub name: String,
    pub address: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub username: String,
    #[serde(default = "default_auth_type")]
    pub auth_type: AuthType,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

fn default_port() -> u16 {
    22
}

fn default_auth_type() -> AuthType {
    AuthType::Key
}

pub fn host_from_input(input: HostInput) -> Host {
    Host {
        id: uuid::Uuid::new_v4().to_string(),
        name: input.name,
        address: input.address,
        port: input.port,
        username: input.username,
        auth_type: input.auth_type,
        key_path: input.key_path,
        notes: input.notes,
        created_at: now(),
    }
}

pub fn list(db: &Db) -> Result<Vec<Host>, String> {
    db.list().map_err(|e| format!("{}: {e}", crate::i18n::t("读取主机列表失败", "Failed to list hosts")))
}

/// 按 id 从数据库加载主机（凭据类操作的唯一受信来源）。
/// 所有需要连接主机的命令都应只接收 host_id 并从这里取 Host，
/// 避免前端传入的 Host 对象把 address/username 指向恶意服务器、
/// 却仍用该 id 对应的已保存密码认证（凭据重定向）。
pub fn load_host(db: &Db, host_id: &str) -> Result<Host, String> {
    db.get_host(host_id)
        .map_err(|e| format!("{}: {e}", crate::i18n::t("读取主机失败", "Failed to read the host")))?
        .ok_or_else(|| crate::i18n::t("主机不存在或已被删除", "The host does not exist or has been deleted").to_string())
}

pub fn create(db: &Db, input: HostInput) -> Result<Host, String> {
    let host = host_from_input(input);
    db.insert(&host)
        .map_err(|e| format!("{}: {e}", crate::i18n::t("保存主机失败", "Failed to save the host")))?;
    Ok(host)
}

pub fn update(db: &Db, host: Host) -> Result<(), String> {
    db.update(&host).map_err(|e| format!("{}: {e}", crate::i18n::t("更新主机失败", "Failed to update the host")))
}

pub fn delete(db: &Db, id: String) -> Result<(), String> {
    // 级联清理该主机的指标/审计/巡检/整改，避免孤儿数据
    db.delete_host_cascade(&id)
        .map_err(|e| format!("{}: {e}", crate::i18n::t("删除主机失败", "Failed to delete the host")))?;
    credentials::delete_password(&id);
    credentials::delete_key_passphrase(&id);
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct ImportResult {
    /// 本次导入（dry_run 预览时表示"将要导入"）的主机数
    pub imported: usize,
    /// 因与已有主机重名而跳过的主机数
    pub skipped: usize,
    /// 因通配规则或空 Host 行被忽略的规则块数
    pub ignored: usize,
}

/// 导入 ~/.ssh/config。
/// `dry_run` 为 true 时只解析统计、不写库，供导入前的确认弹窗展示将要导入的数量。
pub fn import_config(
    db: &Db,
    path: Option<String>,
    dry_run: bool,
) -> Result<ImportResult, String> {
    let path = path.unwrap_or_else(default_ssh_config_path);
    let content =
        fs::read_to_string(&path).map_err(|e| format!("{} {}: {e}", crate::i18n::t("读取失败", "Failed to read"), path))?;
    let parsed = sshconfig::parse(&content);
    let mut existing: HashSet<String> = db
        .list()
        .map_err(|e| format!("{}: {e}", crate::i18n::t("读取主机列表失败", "Failed to list hosts")))?
        .into_iter()
        .map(|h| h.name)
        .collect();
    let (accepted, skipped) = filter_new_hosts(parsed.hosts, &mut existing);
    let imported = accepted.len();
    if !dry_run {
        for input in accepted {
            let host = host_from_input(input);
            db.insert(&host).map_err(|e| format!("{}: {e}", crate::i18n::t("导入主机失败", "Failed to import the host")))?;
        }
    }
    Ok(ImportResult {
        imported,
        skipped,
        ignored: parsed.ignored,
    })
}

fn filter_new_hosts(
    inputs: Vec<HostInput>,
    existing: &mut HashSet<String>,
) -> (Vec<HostInput>, usize) {
    let mut skipped = 0;
    let mut accepted = Vec::new();
    for input in inputs {
        if !existing.insert(input.name.clone()) {
            skipped += 1;
            continue;
        }
        accepted.push(input);
    }
    (accepted, skipped)
}

fn default_ssh_config_path() -> String {
    match crate::util::user_home_dir() {
        Some(home) => home
            .join(".ssh")
            .join("config")
            .to_string_lossy()
            .to_string(),
        None => ".ssh/config".to_string(),
    }
}

#[tauri::command]
pub fn list_hosts(db: State<'_, Arc<Db>>) -> Result<Vec<Host>, String> {
    list(&db)
}

#[tauri::command]
pub fn create_host(db: State<'_, Arc<Db>>, input: HostInput) -> Result<Host, String> {
    create(&db, input)
}

/// 主机连接指纹（地址/端口/用户/认证方式/私钥路径）。
/// 这些字段一旦变化，旧的连接池、SFTP 会话、Agent 历史、监控与在跑任务
/// 都不能继续沿用，否则新命令可能落到旧服务器。
fn connection_changed(saved: &Host, next: &Host) -> bool {
    saved.address != next.address
        || saved.port != next.port
        || saved.username != next.username
        || saved.auth_type != next.auth_type
        || saved.key_path != next.key_path
}

#[tauri::command]
pub async fn update_host(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    agents: State<'_, crate::agent::AgentManager>,
    sftp_sessions: State<'_, crate::sftp::SftpSessionManager>,
    transfers: State<'_, crate::sftp::SftpTransferRegistry>,
    sessions: State<'_, crate::session::SessionManager>,
    russh: State<'_, crate::russh::RusshManager>,
    inspections: State<'_, crate::inspection::InspectionManager>,
    remediations: State<'_, crate::remediation::RemediationManager>,
    host: Host,
) -> Result<(), String> {
    let saved = db
        .get_host(&host.id)
        .map_err(|e| format!("{}: {e}", crate::i18n::t("读取主机失败", "Failed to read the host")))?
        .ok_or_else(|| crate::i18n::t("主机不存在或已被删除", "The host does not exist or has been deleted").to_string())?;
    let changed = connection_changed(&saved, &host);
    update(&db, host.clone())?;
    if changed {
        // 连接信息变更：先取消/清空所有与旧主机绑定的运行时状态，再关闭会话。
        inspections.cancel_for_host(&host.id);
        remediations.cancel_for_host(&host.id);
        agents.reset_host(&host.id);
        // 旧服务器的持久化对话不再适用于新连接，连同数据库记录一并清空
        if let Err(e) = db.delete_ai_conversations_for_host(&host.id) {
            log::warn!("[hosts] clear AI conversations for {} failed: {e}", host.id);
        }
        transfers.cancel_for_host(&host.id);
        sftp_sessions.drop_host(&host.id);
        russh.drop_host(&host.id);
        sessions.close_host(&app, &host.id).await;
        let _ = app.emit(
            "host:connection-changed",
            serde_json::json!({ "host_id": host.id, "deleted": false }),
        );
    }
    Ok(())
}

#[tauri::command]
pub async fn delete_host(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    agents: State<'_, crate::agent::AgentManager>,
    sftp_sessions: State<'_, crate::sftp::SftpSessionManager>,
    transfers: State<'_, crate::sftp::SftpTransferRegistry>,
    sessions: State<'_, crate::session::SessionManager>,
    russh: State<'_, crate::russh::RusshManager>,
    inspections: State<'_, crate::inspection::InspectionManager>,
    remediations: State<'_, crate::remediation::RemediationManager>,
    id: String,
) -> Result<(), String> {
    // 先停掉所有与这台主机绑定的长任务和已认证会话，再删数据库记录。
    inspections.cancel_for_host(&id);
    remediations.cancel_for_host(&id);
    agents.reset_host(&id);
    transfers.cancel_for_host(&id);
    sftp_sessions.drop_host(&id);
    russh.drop_host(&id);
    sessions.close_host(&app, &id).await;
    delete(&db, id.clone())?;
    let _ = app.emit(
        "host:connection-changed",
        serde_json::json!({ "host_id": id, "deleted": true }),
    );
    Ok(())
}

#[tauri::command]
pub fn import_ssh_config(
    db: State<'_, Arc<Db>>,
    path: Option<String>,
    dry_run: bool,
) -> Result<ImportResult, String> {
    import_config(&db, path, dry_run)
}

#[tauri::command]
pub fn save_host_credentials(app: AppHandle, id: String, password: String) -> Result<(), String> {
    let _ = app;
    credentials::save_password(&id, &password)
}

/// 保存主机私钥口令（kind = passphrase），仅用于本地解密加密的私钥文件。
#[tauri::command]
pub fn save_host_key_passphrase(id: String, passphrase: String) -> Result<(), String> {
    credentials::save_key_passphrase(&id, &passphrase)
}

/// 测试主机连接。传入的 Host 来自前端表单（可能是未保存的新主机）。
/// 安全约束：仅当传入的 id 已在库中且 address/port/username 与库中记录一致时，
/// 才允许回退使用该 id 已保存的密码；否则密码认证必须显式传入 password，
/// 防止把已保存凭据发送到任意地址（凭据重定向）。
#[tauri::command]
pub async fn test_host_connection(
    db: State<'_, Arc<Db>>,
    host: Host,
    password: Option<String>,
    passphrase: Option<String>,
) -> Result<TestResult, String> {
    let saved = db
        .get_host(&host.id)
        .map_err(|e| format!("{}: {e}", crate::i18n::t("读取主机失败", "Failed to read the host")))?;
    if let Some(saved) = saved {
        let matches = saved.address == host.address
            && saved.port == host.port
            && saved.username == host.username;
        if !matches {
            // 库中已有该 id，但传入的地址/用户不一致：禁止复用已保存密码
            if host.auth_type == AuthType::Password {
                if password.as_deref().map(str::trim).unwrap_or("").is_empty() {
                    return Ok(TestResult {
                        ok: false,
                        message: crate::i18n::t("主机的连接信息与已保存记录不一致，请显式输入密码后再测试", "The host connection info differs from the saved record; enter the password explicitly before testing").to_string(),
                    });
                }
            }
        }
    } else if host.auth_type == AuthType::Password
        && password.as_deref().map(str::trim).unwrap_or("").is_empty()
    {
        return Ok(TestResult {
            ok: false,
            message: crate::i18n::t("密码认证需要输入密码后再测试", "Password authentication requires entering the password before testing").to_string(),
        });
    }
    // passphrase 只用于本地解密私钥文件，不发往远端，
    // 因此不受上面「地址不一致禁止复用已保存密码」的限制
    match crate::russh::test_connection(&host, password, passphrase).await {
        Ok(message) => Ok(TestResult {
            ok: true,
            message,
        }),
        Err(message) => Ok(TestResult {
            ok: false,
            message,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str) -> HostInput {
        HostInput {
            name: name.to_string(),
            address: format!("{name}.example.com"),
            port: 22,
            username: "root".to_string(),
            auth_type: AuthType::Key,
            key_path: None,
            notes: None,
        }
    }

    #[test]
    fn import_dedups_existing_and_intra_batch_names() {
        let mut existing: HashSet<String> = ["web".to_string()].into_iter().collect();
        let (accepted, skipped) = filter_new_hosts(
            vec![input("web"), input("db"), input("db"), input("cache")],
            &mut existing,
        );
        assert_eq!(skipped, 2);
        let names: Vec<&str> = accepted.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["db", "cache"]);
        let (accepted2, skipped2) =
            filter_new_hosts(vec![input("db"), input("new")], &mut existing);
        assert_eq!(skipped2, 1);
        assert_eq!(accepted2.len(), 1);
        assert_eq!(accepted2[0].name, "new");
    }
}
