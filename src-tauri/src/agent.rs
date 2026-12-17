mod approval;
mod archive;
mod context;
mod context_policy;
mod memory;
mod run;
mod stream;
mod tools;
mod trend;

use crate::credentials;
use crate::db::{AiConversationRecord, Db};
use crate::i18n::{is_en, t};
use crate::models::{Host, PermissionMode, TaskPlan};
use crate::russh::RusshManager;
use crate::session::SessionManager;
use crate::util::now_millis;
use context::{build_context_view, repair_dangling_tool_calls, ContextUsage};
use run::{AgentRun, RunCtx, RunOutcome};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc;
use tools::{system_prompt, tools_schema};

/// 正在运行的 agent 循环的实时态：切换对话 / 切回主机时用它恢复进行中的界面。
#[derive(Default)]
struct LiveState {
    /// 实时事件单调序号：快照携带当前序号，前端据此丢弃已包含在快照中的重放事件
    seq: u64,
    /// 当前流式响应已产生、尚未写入历史的助手文本
    streaming: String,
    /// 已发起但尚未结束（等待审批 / 执行中）的工具调用
    pending_tools: Vec<PendingTool>,
    /// 达到工具轮次上限后等待用户确认的状态
    rounds: Option<LiveRoundsView>,
}

#[derive(Clone)]
struct PendingTool {
    tool_call_id: String,
    name: String,
    args: Value,
    state: ToolState,
    reason: Option<String>,
    timeout_secs: Option<u64>,
    requested_at_ms: u64,
}

/// 单个对话的内存工作副本；历史 / 台账 / 压缩记忆随运行进度落库。
struct Conversation {
    id: String,
    host_id: String,
    title: String,
    /// canonical history：只追加不裁剪，发送视图由 context 模块按窗口生成；
    /// 运行中的循环经租约同步追加，切回对话时可立即看到进行中的内容
    history: Vec<Value>,
    plan: Option<TaskPlan>,
    memory: memory::ContextMemory,
    archive: Arc<archive::OutputArchive>,
    /// 对话级代数：删除 / 主机重置时递增，让正在收尾的旧循环写回被拒
    generation: u64,
    created_at: u64,
    updated_at: u64,
}

impl Conversation {
    fn new(id: String, host_id: String, ts: u64) -> Self {
        Conversation {
            id,
            host_id,
            title: String::new(),
            history: Vec::new(),
            plan: None,
            memory: memory::ContextMemory::default(),
            archive: Arc::new(archive::OutputArchive::default()),
            generation: 0,
            created_at: ts,
            updated_at: ts,
        }
    }
}

/// 一台主机上的全部对话与活动循环。
#[derive(Default)]
struct HostState {
    conversations: HashMap<String, Conversation>,
    /// 同主机同一时刻只允许一个 agent 循环（同一主机多对话共享该互斥约束）
    active: Option<ActiveRun>,
}

/// 一台主机上正在运行的 agent 循环。
struct ActiveRun {
    /// 本轮循环所属的对话 id（审批/继续/停止命令与事件按它路由）
    conversation_id: String,
    /// 单调递增的登记令牌，RunLease 释放时据此区分新旧登记
    token: u64,
    /// 循环的控制通道，命令层 clone 后 try_send 控制消息
    control: mpsc::Sender<Control>,
    /// 运行中的实时态（流式文本 / 待审批工具 / 轮次确认）
    live: LiveState,
}

#[derive(Default)]
pub struct AgentManager {
    /// 按 host_id 索引的主机对话状态（对话 / 活动循环同锁管理）
    hosts: Mutex<HashMap<String, HostState>>,
    /// 活动循环的登记令牌序列
    next_run_token: AtomicU64,
    /// 不支持 stream_options.include_usage 的平台（按模型缓存），避免每次请求都重试。
    usage_unsupported: Mutex<HashSet<String>>,
    /// 每模型的估算校准系数（实测 / 本地估算 的 EMA），平台不返回 usage 时用于修正显示。
    calibration: Mutex<HashMap<String, f64>>,
}

/// 历史对话列表项。
#[derive(Clone, Serialize)]
pub struct ConversationSummary {
    pub id: String,
    pub host_id: String,
    pub title: String,
    /// 毫秒时间戳
    pub created_at: u64,
    /// 毫秒时间戳
    pub updated_at: u64,
    /// 该对话是否正在运行（同主机同一时刻至多一个）
    pub running: bool,
}

/// 进行中的待审批 / 执行中工具卡片快照。
#[derive(Clone, Serialize)]
pub struct PendingToolView {
    pub tool_call_id: String,
    pub name: String,
    pub args: Value,
    pub state: ToolState,
    pub reason: Option<String>,
    pub timeout_secs: Option<u64>,
    /// 请求审批时刻（毫秒），恢复后倒计时据此续算
    pub requested_at_ms: u64,
}

/// 达到轮次上限后等待继续确认的快照。
#[derive(Clone, Serialize)]
pub struct LiveRoundsView {
    pub rounds_done: u32,
    pub batch: u32,
    pub timeout_secs: u64,
}

/// 运行中对话的实时快照。
#[derive(Clone, Serialize)]
pub struct LiveSnapshot {
    /// 快照包含到的实时事件序号（前端丢弃序号不大于它的事件）
    pub seq: u64,
    pub streaming: String,
    pub pending_tools: Vec<PendingToolView>,
    pub rounds: Option<LiveRoundsView>,
}

/// 打开 / 切回某个对话时返回的完整视图。
#[derive(Clone, Serialize)]
pub struct ConversationState {
    pub id: String,
    pub host_id: String,
    pub title: String,
    pub history: Vec<Value>,
    pub plan: Option<TaskPlan>,
    pub running: bool,
    pub live: Option<LiveSnapshot>,
}

/// 同主机 agent 循环的独占租约：持有期间该主机拒绝新的循环登记；
/// 删除对话 / 主机重置会让代数失效，之后经租约的写回全部被拒。
/// Drop 时自动释放登记，覆盖所有提前返回路径（包括 `?`），
/// 避免忘记清理导致该主机永久无法再发起对话。
struct RunLease<'a> {
    /// 共享的 agent 状态（写回历史 / 台账、释放登记都经它）
    agents: &'a AgentManager,
    /// 本租约所属的主机 id
    host_id: String,
    /// 本租约所属的对话 id
    conversation_id: String,
    /// 登记令牌：Drop 时据此区分新旧登记，防止误删后来者
    token: u64,
    /// 登记时看到的对话代数；删除 / 重置后代数或条目失效，本租约的写回随之作废
    generation: u64,
    /// 创建会话时绑定的输出归档：删除 / 重置后新对话拿到新实例，
    /// 本租约仍可读写旧归档收尾，但新旧引用互不可见
    archive: Arc<archive::OutputArchive>,
}

pub enum Control {
    Approve {
        tool_call_id: String,
        allow: bool,
    },
    /// 达到工具轮次上限后，用户选择是否继续执行下一批
    Continue {
        allow: bool,
    },
    Cancel,
}

/// 启动时回收残留的归档目录：上次运行（含崩溃/强杀）留下的归档经
/// .live 文件锁识别——仍被进程持有的目录锁拿不到会跳过，锁拿得到即
/// 无主、安全删除。请在后台线程调用：目录多/大时逐个删除可能耗时。
pub(crate) fn archive_startup_sweep() {
    archive::sweep_stale_archives();
}

/// 从首条用户消息生成对话标题：取第一行非空文本，截断到 48 字符。
fn conversation_title(message: &str) -> String {
    let line = message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let mut chars = line.chars();
    let head: String = chars.by_ref().take(48).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// 内存对话 → 数据库记录（序列化失败时退化为空历史，避免整次保存失败）。
fn conversation_record(conv: &Conversation) -> AiConversationRecord {
    AiConversationRecord {
        id: conv.id.clone(),
        host_id: conv.host_id.clone(),
        title: conv.title.clone(),
        history_json: serde_json::to_string(&conv.history).unwrap_or_else(|_| "[]".to_string()),
        plan_json: conv
            .plan
            .as_ref()
            .and_then(|plan| serde_json::to_string(plan).ok()),
        memory_json: serde_json::to_string(&conv.memory).ok(),
        created_at: conv.created_at,
        updated_at: conv.updated_at,
    }
}

impl AgentManager {
    /// 查找某个对话当前登记的控制通道（对话 id 全局唯一，重新连接后仍可审批/停止）。
    fn control_sender(&self, conversation_id: &str) -> Option<mpsc::Sender<Control>> {
        self.hosts
            .lock()
            .unwrap()
            .values()
            .find_map(|host| {
                host.active
                    .as_ref()
                    .filter(|run| run.conversation_id == conversation_id)
                    .map(|run| run.control.clone())
            })
    }

    fn history(&self, host_id: &str, conversation_id: &str) -> Vec<Value> {
        self.hosts
            .lock()
            .unwrap()
            .get(host_id)
            .and_then(|host| host.conversations.get(conversation_id))
            .map(|conv| conv.history.clone())
            .unwrap_or_default()
    }

    fn plan(&self, host_id: &str, conversation_id: &str) -> Option<TaskPlan> {
        self.hosts
            .lock()
            .unwrap()
            .get(host_id)
            .and_then(|host| host.conversations.get(conversation_id))
            .and_then(|conv| conv.plan.clone())
    }

    /// 取该对话已提交的压缩记忆（摘要检查点 + 回退标记）副本
    fn memory(&self, host_id: &str, conversation_id: &str) -> memory::ContextMemory {
        self.hosts
            .lock()
            .unwrap()
            .get(host_id)
            .and_then(|host| host.conversations.get(conversation_id))
            .map(|conv| conv.memory.clone())
            .unwrap_or_default()
    }

    /// 注入系统提示 / 用量估算的台账文本块：空台账返回 None。
    fn plan_block(&self, host_id: &str, conversation_id: &str) -> Option<String> {
        self.plan(host_id, conversation_id)
            .map(|plan| plan.render_block())
            .filter(|block| !block.trim().is_empty())
    }

    /// 从数据库把一个对话载入内存（已载入则直接返回）；主机不匹配或不存在时报错。
    /// 整个「检查内存 → 读库 → 插入」在 hosts 锁内完成，
    /// 与删除对话（同样在锁内删库）串行，避免并发读把已删除对话重新载入成僵尸条目。
    fn ensure_conversation_loaded(
        &self,
        db: &Db,
        host_id: &str,
        conversation_id: &str,
    ) -> Result<(), String> {
        let missing = || {
            t(
                "对话不存在或已被删除，请刷新对话列表",
                "The conversation does not exist or was deleted; refresh the conversation list",
            )
            .to_string()
        };
        let mut hosts = self.hosts.lock().unwrap();
        if hosts
            .get(host_id)
            .is_some_and(|host| host.conversations.contains_key(conversation_id))
        {
            return Ok(());
        }
        let row = db
            .get_ai_conversation(conversation_id)
            .map_err(|e| {
                format!(
                    "{}: {e}",
                    t("读取对话记录失败", "Failed to read conversation records")
                )
            })?
            .ok_or_else(missing)?;
        if row.host_id != host_id {
            return Err(missing());
        }
        let history: Vec<Value> = serde_json::from_str(&row.history_json).unwrap_or_else(|e| {
            log::warn!("[agent] invalid conversation history JSON ({}): {e}", row.id);
            Vec::new()
        });
        let plan: Option<TaskPlan> = row.plan_json.as_deref().and_then(|raw| {
            match serde_json::from_str(raw) {
                Ok(plan) => Some(plan),
                Err(e) => {
                    log::warn!("[agent] invalid conversation plan JSON ({}): {e}", row.id);
                    None
                }
            }
        });
        let memory: memory::ContextMemory = row
            .memory_json
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
        let host = hosts.entry(host_id.to_string()).or_default();
        host.conversations.entry(row.id.clone()).or_insert_with(|| Conversation {
            id: row.id,
            host_id: host_id.to_string(),
            title: row.title,
            history,
            plan,
            memory,
            archive: Arc::new(archive::OutputArchive::default()),
            generation: 0,
            created_at: row.created_at,
            updated_at: row.updated_at,
        });
        Ok(())
    }

    /// 新建一个空对话：先落库再放入内存，避免只存在于内存的孤儿条目。
    fn create_conversation(
        &self,
        db: &Db,
        host_id: &str,
    ) -> Result<ConversationSummary, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now_millis();
        let conv = Conversation::new(id.clone(), host_id.to_string(), ts);
        let record = conversation_record(&conv);
        db.save_ai_conversation(&record).map_err(|e| {
            format!(
                "{}: {e}",
                t("保存对话记录失败", "Failed to save conversation record")
            )
        })?;
        self.hosts
            .lock()
            .unwrap()
            .entry(host_id.to_string())
            .or_default()
            .conversations
            .insert(id.clone(), conv);
        Ok(ConversationSummary {
            id,
            host_id: host_id.to_string(),
            title: String::new(),
            created_at: ts,
            updated_at: ts,
            running: false,
        })
    }

    /// 某主机的历史对话列表（最近更新在前；未发过消息且未在运行的空对话不展示）。
    fn list_conversations(
        &self,
        db: &Db,
        host_id: &str,
    ) -> Result<Vec<ConversationSummary>, String> {
        let rows = db.list_ai_conversation_summaries(host_id).map_err(|e| {
            format!(
                "{}: {e}",
                t("读取对话记录失败", "Failed to read conversation records")
            )
        })?;
        let hosts = self.hosts.lock().unwrap();
        let host = hosts.get(host_id);
        let running_id = host
            .and_then(|host| host.active.as_ref())
            .map(|run| run.conversation_id.clone());
        // id -> (title, created_at, updated_at, has_messages)
        let mut merged: HashMap<String, (String, u64, u64, bool)> = rows
            .into_iter()
            .map(|row| {
                (
                    row.id,
                    (row.title, row.created_at, row.updated_at, row.has_messages),
                )
            })
            .collect();
        if let Some(host) = host {
            for conv in host.conversations.values() {
                let is_running = running_id.as_deref() == Some(conv.id.as_str());
                let entry = merged
                    .entry(conv.id.clone())
                    .or_insert_with(|| (String::new(), conv.created_at, conv.updated_at, false));
                entry.0 = conv.title.clone();
                entry.1 = conv.created_at;
                entry.2 = conv.updated_at;
                entry.3 = !conv.history.is_empty() || is_running;
            }
        }
        let mut list: Vec<ConversationSummary> = merged
            .into_iter()
            .filter(|(id, (_, _, _, has_messages))| {
                *has_messages || running_id.as_deref() == Some(id.as_str())
            })
            .map(|(id, (title, created_at, updated_at, _))| ConversationSummary {
                running: running_id.as_deref() == Some(id.as_str()),
                id,
                host_id: host_id.to_string(),
                title,
                created_at,
                updated_at,
            })
            .collect();
        list.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then(b.created_at.cmp(&a.created_at))
                .then(a.id.cmp(&b.id))
        });
        Ok(list)
    }

    /// 读取单个对话的完整展示视图（含进行中内容与实时运行态）。
    fn conversation_state(
        &self,
        db: &Db,
        host_id: &str,
        conversation_id: &str,
    ) -> Result<ConversationState, String> {
        self.ensure_conversation_loaded(db, host_id, conversation_id)?;
        let hosts = self.hosts.lock().unwrap();
        let host = hosts.get(host_id).ok_or_else(|| {
            t(
                "对话不存在或已被删除，请刷新对话列表",
                "The conversation does not exist or was deleted; refresh the conversation list",
            )
            .to_string()
        })?;
        let conv = host.conversations.get(conversation_id).ok_or_else(|| {
            t(
                "对话不存在或已被删除，请刷新对话列表",
                "The conversation does not exist or was deleted; refresh the conversation list",
            )
            .to_string()
        })?;
        let (running, live) = match host
            .active
            .as_ref()
            .filter(|run| run.conversation_id == conversation_id)
        {
            Some(active) => (
                true,
                Some(LiveSnapshot {
                    seq: active.live.seq,
                    streaming: active.live.streaming.clone(),
                    pending_tools: active
                        .live
                        .pending_tools
                        .iter()
                        .map(|tool| PendingToolView {
                            tool_call_id: tool.tool_call_id.clone(),
                            name: tool.name.clone(),
                            args: tool.args.clone(),
                            state: tool.state,
                            reason: tool.reason.clone(),
                            timeout_secs: tool.timeout_secs,
                            requested_at_ms: tool.requested_at_ms,
                        })
                        .collect(),
                    rounds: active.live.rounds.clone(),
                }),
            ),
            None => (false, None),
        };
        Ok(ConversationState {
            id: conv.id.clone(),
            host_id: conv.host_id.clone(),
            title: conv.title.clone(),
            history: conv
                .history
                .iter()
                .cloned()
                .map(history_entry_for_display)
                .collect(),
            plan: conv.plan.clone(),
            running,
            live,
        })
    }

    /// 删除一个对话（含数据库记录）；若该对话正在运行则发送取消并让旧循环写回作废。
    /// 移除内存条目与删库在 hosts 锁内完成，与对话载入串行，避免删除后又被读回内存。
    fn delete_conversation(
        &self,
        db: &Db,
        host_id: &str,
        conversation_id: &str,
    ) -> Result<(), String> {
        let (sender, db_result) = {
            let mut hosts = self.hosts.lock().unwrap();
            let sender = match hosts.get_mut(host_id) {
                Some(host) => {
                    host.conversations.remove(conversation_id);
                    host.active
                        .as_ref()
                        .filter(|run| run.conversation_id == conversation_id)
                        .map(|run| run.control.clone())
                }
                None => None,
            };
            let db_result = db.delete_ai_conversation(host_id, conversation_id);
            (sender, db_result)
        };
        // 锁外发送：try_send 不阻塞，但保持「锁内只改状态」的惯例
        if let Some(tx) = sender {
            let _ = tx.try_send(Control::Cancel);
        }
        db_result.map_err(|e| {
            format!(
                "{}: {e}",
                t("删除对话记录失败", "Failed to delete conversation record")
            )
        })?;
        Ok(())
    }

    /// 清空一台主机的全部内存对话并取消其活动循环（删除主机 / 连接信息变更时用）。
    /// 主机条目保留，直到退出中的旧循环释放登记，避免重置窗口内新循环与旧循环并发。
    pub(crate) fn reset_host(&self, host_id: &str) {
        let sender = {
            let mut hosts = self.hosts.lock().unwrap();
            let host = hosts.entry(host_id.to_string()).or_default();
            for conv in host.conversations.values_mut() {
                conv.generation += 1;
            }
            host.conversations.clear();
            host.active.as_ref().map(|run| run.control.clone())
        };
        // 锁外发送：try_send 不阻塞，但保持「锁内只改状态」的惯例
        if let Some(tx) = sender {
            let _ = tx.try_send(Control::Cancel);
        }
    }

    /// 尝试登记该主机的活动 agent 循环；同主机已有循环在跑时返回 Ok(None)。
    /// 对话不存在（或主机不匹配）时返回 Err。
    /// 成功时返回独占租约（Drop 自动释放登记）与控制通道接收端。
    fn try_acquire_run(
        &self,
        host_id: &str,
        conversation_id: &str,
    ) -> Result<Option<(RunLease<'_>, mpsc::Receiver<Control>)>, String> {
        let mut hosts = self.hosts.lock().unwrap();
        let host = hosts.entry(host_id.to_string()).or_default();
        if host.active.is_some() {
            return Ok(None);
        }
        let Some(conv) = host.conversations.get(conversation_id) else {
            return Err(t(
                "对话不存在或已被删除，请刷新对话列表",
                "The conversation does not exist or was deleted; refresh the conversation list",
            )
            .to_string());
        };
        let generation = conv.generation;
        let archive = conv.archive.clone();
        let (tx, rx) = mpsc::channel(8);
        let token = self.next_run_token.fetch_add(1, Ordering::Relaxed);
        host.active = Some(ActiveRun {
            conversation_id: conversation_id.to_string(),
            token,
            control: tx,
            live: LiveState::default(),
        });
        Ok(Some((
            RunLease {
                agents: self,
                host_id: host_id.to_string(),
                conversation_id: conversation_id.to_string(),
                token,
                generation,
                archive,
            },
            rx,
        )))
    }

    /// 进程退出前显式清理所有对话的归档目录：Tauri 的 run() 最终走
    /// process::exit，Drop 的后台线程清理不可靠。收集全部归档后在专用
    /// 线程上同步删除并用通道做有界等待；超时残留由下次启动的清扫兜底
    /// （.live 文件锁随进程退出由操作系统释放，清扫据此判定无主）。
    pub(crate) fn cleanup_archives(&self) {
        let archives: Vec<Arc<archive::OutputArchive>> = self
            .hosts
            .lock()
            .unwrap()
            .values()
            .flat_map(|host| {
                host.conversations
                    .values()
                    .map(|conv| conv.archive.clone())
            })
            .collect();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let _ = std::thread::Builder::new()
            .name("archive-shutdown".into())
            .spawn(move || {
                for archive in &archives {
                    archive.cleanup_now();
                }
                let _ = done_tx.send(());
            });
        let _ = done_rx.recv_timeout(Duration::from_secs(5));
    }

    /// 等待上一个循环释放（停止 / 删除后旧循环退出需要少许时间），
    /// 超时才视为真正冲突（另一对话或标签页在用）。
    async fn acquire_run(
        &self,
        host_id: &str,
        conversation_id: &str,
    ) -> Result<Option<(RunLease<'_>, mpsc::Receiver<Control>)>, String> {
        // 同主机另一个仍在的对话正在运行：它不会为本次请求让出，直接报占用（前端提供切换入口），
        // 不再空等 10 秒；若活动循环所属对话已被删除 / 重置（僵尸循环正在退出），
        // 则落入下方等待循环，等它释放后正常接管。
        let busy_elsewhere = {
            let hosts = self.hosts.lock().unwrap();
            hosts.get(host_id).is_some_and(|host| {
                host.active.as_ref().is_some_and(|run| {
                    run.conversation_id != conversation_id
                        && host.conversations.contains_key(&run.conversation_id)
                })
            })
        };
        if busy_elsewhere {
            return Ok(None);
        }
        for _ in 0..ACTIVE_WAIT_SECS * 10 {
            match self.try_acquire_run(host_id, conversation_id) {
                Ok(Some(acquired)) => return Ok(Some(acquired)),
                Ok(None) => tokio::time::sleep(Duration::from_millis(100)).await,
                Err(e) => return Err(e),
            }
        }
        self.try_acquire_run(host_id, conversation_id)
    }

    fn usage_unsupported(&self, key: &str) -> bool {
        self.usage_unsupported.lock().unwrap().contains(key)
    }

    fn mark_usage_unsupported(&self, key: &str) {
        self.usage_unsupported
            .lock()
            .unwrap()
            .insert(key.to_string());
    }

    fn calibration_factor(&self, key: &str) -> f64 {
        *self.calibration.lock().unwrap().get(key).unwrap_or(&1.0)
    }

    /// 用平台实测 prompt_tokens 校准本地估算：EMA 收敛，限制在 0.25–4.0 之间，
    /// 避免个别异常值把系数拉飞。
    fn update_calibration(&self, key: &str, actual: usize, estimated: usize) {
        if estimated == 0 {
            return;
        }
        let ratio = (actual as f64 / estimated as f64).clamp(0.25, 4.0);
        let mut map = self.calibration.lock().unwrap();
        let entry = map.entry(key.to_string()).or_insert(1.0);
        *entry = (*entry * 0.7 + ratio * 0.3).clamp(0.25, 4.0);
    }
}

impl<'a> RunLease<'a> {
    /// 仅当对话仍存在且代数未被删除 / 重置作废时，在锁内执行 `f`。
    /// 「比对代数 + 写入」在同一把锁内完成，删除 / 重置无法插进中间。
    fn with_current<R>(&self, f: impl FnOnce(&mut Conversation) -> R) -> Option<R> {
        let mut hosts = self.agents.hosts.lock().unwrap();
        let host = hosts.get_mut(&self.host_id)?;
        let conv = host.conversations.get_mut(&self.conversation_id)?;
        if conv.generation != self.generation {
            return None;
        }
        Some(f(conv))
    }

    /// 把本轮新增消息同步到对话历史（进行中的内容切回对话即可见）。
    /// `clear_streaming`：助手消息落盘后清空流式缓冲，避免快照重复拼接正文。
    fn push_history_message(&self, msg: Value, clear_streaming: bool) -> bool {
        let mut hosts = self.agents.hosts.lock().unwrap();
        let Some(host) = hosts.get_mut(&self.host_id) else {
            return false;
        };
        let ok = match host.conversations.get_mut(&self.conversation_id) {
            Some(conv) if conv.generation == self.generation => {
                conv.history.push(msg);
                conv.updated_at = now_millis();
                true
            }
            _ => false,
        };
        if ok && clear_streaming {
            if let Some(active) = host.active.as_mut() {
                if active.token == self.token {
                    active.live.streaming.clear();
                }
            }
        }
        ok
    }

    /// 记录本轮用户消息：同步系统提示词与用户消息到对话历史、按首条消息设置标题，并立即落库。
    fn record_user_message(
        &self,
        db: &Db,
        system: &str,
        msg: &Value,
        raw_message: &str,
    ) -> bool {
        let mut hosts = self.agents.hosts.lock().unwrap();
        let Some(host) = hosts.get_mut(&self.host_id) else {
            return false;
        };
        let Some(conv) = host.conversations.get_mut(&self.conversation_id) else {
            return false;
        };
        if conv.generation != self.generation {
            return false;
        }
        // 与 refresh_system_prompt 同口径：首条是 system 则替换，否则补到最前
        if conv
            .history
            .first()
            .and_then(|first| first.get("role"))
            .and_then(|role| role.as_str())
            == Some("system")
        {
            conv.history[0]["content"] = serde_json::json!(system);
        } else {
            conv.history.insert(
                0,
                serde_json::json!({
                    "role": "system",
                    "content": system,
                }),
            );
        }
        conv.history.push(msg.clone());
        if conv.title.is_empty() {
            let title = conversation_title(raw_message);
            if !title.is_empty() {
                conv.title = title;
            }
        }
        conv.updated_at = now_millis();
        if let Err(e) = db.save_ai_conversation(&conversation_record(conv)) {
            log::warn!(
                "[agent] {}: {e}",
                t("保存对话记录失败", "Failed to save conversation record")
            );
        }
        true
    }

    /// 循环结束时把完整历史与压缩记忆原子写回该对话并落库；
    /// 返回 false 表示期间对话被删除 / 重置，写回被丢弃。
    fn commit_run(&self, db: &Db, history: Vec<Value>, memory: memory::ContextMemory) -> bool {
        let pruned = prune_old_images(history);
        // 大历史序列化放在锁外完成，避免长时间阻塞其他命令
        let history_json = match serde_json::to_string(&pruned) {
            Ok(json) => json,
            Err(e) => {
                log::warn!("[agent] serialize conversation history failed: {e}");
                return false;
            }
        };
        let memory_json = serde_json::to_string(&memory).ok();
        let mut hosts = self.agents.hosts.lock().unwrap();
        let Some(host) = hosts.get_mut(&self.host_id) else {
            return false;
        };
        let Some(conv) = host.conversations.get_mut(&self.conversation_id) else {
            return false;
        };
        if conv.generation != self.generation {
            return false;
        }
        conv.history = pruned;
        conv.memory = memory;
        conv.updated_at = now_millis();
        let record = AiConversationRecord {
            id: conv.id.clone(),
            host_id: conv.host_id.clone(),
            title: conv.title.clone(),
            history_json,
            plan_json: conv
                .plan
                .as_ref()
                .and_then(|plan| serde_json::to_string(plan).ok()),
            memory_json,
            created_at: conv.created_at,
            updated_at: conv.updated_at,
        };
        if let Err(e) = db.save_ai_conversation(&record) {
            log::warn!(
                "[agent] {}: {e}",
                t("保存对话记录失败", "Failed to save conversation record")
            );
        }
        true
    }

    /// 更新该对话的任务台账并落库；返回 false 表示期间对话被删除 / 重置。
    fn set_plan(&self, db: &Db, plan: TaskPlan) -> bool {
        self.with_current(|conv| {
            conv.plan = Some(plan);
            conv.updated_at = now_millis();
            let plan_json = conv
                .plan
                .as_ref()
                .and_then(|plan| serde_json::to_string(plan).ok());
            if let Err(e) =
                db.update_ai_conversation_plan(&conv.id, plan_json.as_deref(), conv.updated_at)
            {
                log::warn!(
                    "[agent] {}: {e}",
                    t("保存对话记录失败", "Failed to save conversation record")
                );
            }
        })
        .is_some()
    }

    /// 在当前活动循环（且令牌仍指向本轮）的实时态上执行修改。
    fn with_active_live<R>(&self, f: impl FnOnce(&mut LiveState) -> R) -> Option<R> {
        let mut hosts = self.agents.hosts.lock().unwrap();
        let active = hosts
            .get_mut(&self.host_id)
            .and_then(|host| host.active.as_mut())?;
        if active.token != self.token {
            return None;
        }
        Some(f(&mut active.live))
    }

    /// 仅推进实时事件序号（台账等不归属实时态但需参与快照去重的事件）。
    fn bump_live_seq(&self) -> u64 {
        self.with_active_live(|live| {
            live.seq += 1;
            live.seq
        })
        .unwrap_or(0)
    }

    /// 追加流式正文增量（供切回正在输出的对话时恢复已输出内容）。
    fn push_streaming(&self, delta: &str) -> u64 {
        self.with_active_live(|live| {
            live.seq += 1;
            live.streaming.push_str(delta);
            live.seq
        })
        .unwrap_or(0)
    }

    /// 工具进入等待审批态：登记到待处理列表（含审批原因与请求时刻）。
    fn live_tool_request(
        &self,
        call_id: &str,
        name: &str,
        args: &Value,
        reason: &str,
        timeout_secs: u64,
    ) -> u64 {
        let requested_at_ms = now_millis();
        self.with_active_live(|live| {
            live.seq += 1;
            if let Some(tool) = live
                .pending_tools
                .iter_mut()
                .find(|tool| tool.tool_call_id == call_id)
            {
                tool.name = name.to_string();
                tool.args = args.clone();
                tool.state = ToolState::Request;
                tool.reason = Some(reason.to_string());
                tool.timeout_secs = Some(timeout_secs);
                tool.requested_at_ms = requested_at_ms;
            } else {
                live.pending_tools.push(PendingTool {
                    tool_call_id: call_id.to_string(),
                    name: name.to_string(),
                    args: args.clone(),
                    state: ToolState::Request,
                    reason: Some(reason.to_string()),
                    timeout_secs: Some(timeout_secs),
                    requested_at_ms,
                });
            }
            live.seq
        })
        .unwrap_or(0)
    }

    /// 工具开始执行（或自动放行）：登记 / 更新为执行中态。
    fn live_tool_running(&self, call_id: &str, name: &str, args: &Value) -> u64 {
        self.with_active_live(|live| {
            live.seq += 1;
            if let Some(tool) = live
                .pending_tools
                .iter_mut()
                .find(|tool| tool.tool_call_id == call_id)
            {
                tool.name = name.to_string();
                tool.args = args.clone();
                tool.state = ToolState::Running;
            } else {
                live.pending_tools.push(PendingTool {
                    tool_call_id: call_id.to_string(),
                    name: name.to_string(),
                    args: args.clone(),
                    state: ToolState::Running,
                    reason: None,
                    timeout_secs: None,
                    requested_at_ms: now_millis(),
                });
            }
            live.seq
        })
        .unwrap_or(0)
    }

    /// 工具已产生最终结果（完成 / 拒绝 / 出错）：移出待处理列表。
    fn live_tool_finished(&self, call_id: &str) -> u64 {
        self.with_active_live(|live| {
            live.seq += 1;
            live.pending_tools
                .retain(|tool| tool.tool_call_id != call_id);
            live.seq
        })
        .unwrap_or(0)
    }

    /// 更新 / 清除「轮次上限等待继续确认」状态。
    fn live_set_rounds(&self, rounds: Option<LiveRoundsView>) -> u64 {
        self.with_active_live(|live| {
            live.seq += 1;
            live.rounds = rounds;
            live.seq
        })
        .unwrap_or(0)
    }
}

/// canonical history 只保留最近的有限张图片，旧图替换为文本占位符。
/// 图片是 base64 data URL，单张可达数 MB；只追加不清理会让长会话内存/落库无界增长。
const MAX_RETAINED_IMAGES: usize = 12;

fn prune_old_images(mut history: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let mut kept = 0usize;
    for message in history.iter_mut().rev() {
        let Some(parts) = message.get_mut("content").and_then(|c| c.as_array_mut()) else {
            continue;
        };
        for part in parts.iter_mut().rev() {
            if part.get("type").and_then(|t| t.as_str()) != Some("image_url") {
                continue;
            }
            if kept < MAX_RETAINED_IMAGES {
                kept += 1;
            } else {
                *part = serde_json::json!({
                    "type": "text",
                    "text": t(
                        "[较早的图片已从历史中移除以控制内存]",
                        "[an older image was removed from history to bound memory]",
                    ),
                });
            }
        }
    }
    history
}

impl Drop for RunLease<'_> {
    fn drop(&mut self) {
        // 仅当登记仍指向本轮（token 相同）时才清除，防止误删后来者
        // （理论上同主机已被独占，这里是防御性判断）
        let mut hosts = self.agents.hosts.lock().unwrap();
        if let Some(host) = hosts.get_mut(&self.host_id) {
            if host
                .active
                .as_ref()
                .is_some_and(|run| run.token == self.token)
            {
                host.active = None;
            }
        }
    }
}

/// `ai:tool` 事件的工具状态（小写序列化，与前端 ToolState 类型一致）。
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ToolState {
    /// 等待用户审批
    Request,
    /// 被拒绝（用户拒绝 / 等待超时 / 用户中断）
    Denied,
    /// 正在执行
    Running,
    /// 执行完成，output 携带结果
    Result,
    /// 执行或前置校验出错，output 携带错误文本
    Error,
}

#[derive(Clone, Serialize)]
pub struct AiStream {
    pub session_id: u32,
    pub conversation_id: String,
    /// 实时事件序号（快照去重用）
    pub seq: u64,
    pub delta: String,
}

#[derive(Clone, Serialize)]
pub struct AiTool {
    pub session_id: u32,
    pub conversation_id: String,
    /// 实时事件序号（快照去重用）
    pub seq: u64,
    pub tool_call_id: String,
    pub name: String,
    pub args: serde_json::Value,
    pub state: ToolState,
    pub output: Option<String>,
    /// request/denied 态附带：审批原因（命中规则 / 内置危险 / 模型标记 / 全部审核）
    pub reason: Option<String>,
    /// request 态附带：审批超时秒数，超时按拒绝处理
    pub timeout_secs: Option<u64>,
}

#[derive(Clone, Serialize)]
pub struct AiDone {
    pub session_id: u32,
    pub conversation_id: String,
}

#[derive(Clone, Serialize)]
pub struct AiError {
    pub session_id: u32,
    pub conversation_id: String,
    pub message: String,
}

#[derive(Clone, Serialize)]
pub struct AiPlan {
    pub session_id: u32,
    pub conversation_id: String,
    /// 实时事件序号（快照去重用）
    pub seq: u64,
    pub plan: TaskPlan,
}

/// 达到工具轮次上限时下发，前端据此弹出「继续 / 停止」确认卡片。
#[derive(Clone, Serialize)]
pub struct AiRoundsExhausted {
    pub session_id: u32,
    pub conversation_id: String,
    /// 实时事件序号（快照去重用）
    pub seq: u64,
    /// 本批已完成的模型往返轮次
    pub rounds_done: u32,
    /// 每次「继续」追加的轮次数
    pub batch: u32,
    /// 等待继续确认的秒数，超时按停止处理
    pub timeout_secs: u64,
}

/// 继续确认已处理（用户选择或超时），前端据此关闭确认卡片。
#[derive(Clone, Serialize)]
pub struct AiRoundsResolved {
    pub session_id: u32,
    pub conversation_id: String,
    /// 实时事件序号（快照去重用）
    pub seq: u64,
    pub continued: bool,
    /// 是否因等待超时而自动停止（仅在 `continued = false` 时有意义）
    pub timed_out: bool,
}

/// `chat` 的请求参数聚合体（从 Tauri 命令参数整理而来）。
struct ChatRequest {
    /// 发起对话的前端会话 id（会话→主机解析与事件路由）
    session_id: u32,
    /// 目标对话 id
    conversation_id: String,
    /// 用户消息文本
    message: String,
    /// 审批权限模式
    permission_mode: PermissionMode,
    /// 随消息附带的图片（data URL，前端已压缩；可为空）
    images: Vec<String>,
}

/// `images`：随消息附带的图片（data URL，如 `data:image/jpeg;base64,...`），前端已压缩。
/// 仅当当前模型在 AI 配置中勾选「支持图片」时才允许非空。
#[tauri::command]
pub async fn agent_chat(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    sessions: State<'_, SessionManager>,
    agents: State<'_, AgentManager>,
    session_id: u32,
    conversation_id: String,
    message: String,
    permission_mode: PermissionMode,
    images: Option<Vec<String>>,
) -> Result<(), String> {
    let request = ChatRequest {
        session_id,
        conversation_id: conversation_id.clone(),
        message,
        permission_mode,
        images: images.unwrap_or_default(),
    };
    let outcome = chat(&app, &db, &sessions, &agents, request).await;
    // 终态事件统一在这里下发一次：历史已提交、租约已释放之后。
    // 用户中断不发 ai:done：前端点「停止」时已自行复位，避免误伤紧随其后的新一轮。
    match &outcome {
        Ok(RunOutcome::Done) => {
            let _ = app.emit(
                "ai:done",
                AiDone {
                    session_id,
                    conversation_id: conversation_id.clone(),
                },
            );
        }
        Ok(RunOutcome::Cancelled) => {}
        Err(message) => {
            let _ = app.emit(
                "ai:error",
                AiError {
                    session_id,
                    conversation_id: conversation_id.clone(),
                    message: message.clone(),
                },
            );
        }
    }
    outcome.map(|_| ())
}

/// 一轮 AI 对话：准备请求上下文，执行 agent 循环，把历史经租约写回。
/// 返回循环终态；事件下发（ai:done/ai:error）由调用方统一处理。
async fn chat(
    app: &AppHandle,
    db: &Db,
    sessions: &SessionManager,
    agents: &AgentManager,
    req: ChatRequest,
) -> Result<RunOutcome, String> {
    let host = sessions.host(req.session_id).ok_or_else(|| {
        t(
            "会话不存在或已断开",
            "Session does not exist or is disconnected",
        )
        .to_string()
    })?;
    agents.ensure_conversation_loaded(db, &host.id, &req.conversation_id)?;
    // 同主机只允许一个 agent 循环（同一主机多对话共享该约束）。
    // 租约在函数返回（含任何 ? 提前返回）时自动释放登记。
    let (lease, rx) = agents
        .acquire_run(&host.id, &req.conversation_id)
        .await?
        .ok_or_else(|| {
            t(
                "该主机已有正在进行的 AI 对话（可能在另一个对话或标签页），请等其完成或停止后再发送",
                "This host already has an AI conversation in progress (possibly in another conversation or tab); wait for it to finish or stop it before sending",
            )
            .to_string()
        })?;
    let (provider, model_info) = crate::ai::resolve_active_ai_model(db)?;
    let model = model_info.model.clone();
    let context_window = model_info.context_window;
    validate_images(&req.images, model_info.supports_vision)?;
    log::info!(
        "[agent] {}: {}（{}，{} {} tokens）",
        t("使用模型", "using model"),
        model,
        provider.name,
        t("窗口", "window"),
        context_window
    );
    let api_key = credentials::get_api_key(&provider.id).ok_or_else(|| {
        t(
            "API Key 未找到，请在 AI 配置中检查",
            "API Key not found; check your AI settings",
        )
        .to_string()
    })?;
    let danger_rules: Vec<String> = db
        .list_ai_rules()
        .map_err(|e| {
            format!(
                "{}: {e}",
                t("读取智能审核规则失败", "Failed to read smart approval rules")
            )
        })?
        .into_iter()
        .map(|r| r.pattern)
        .collect();

    // 不能用整体 timeout：流式回复的合法总时长可能远超 120s。
    // read_timeout 限定的是相邻数据块之间的最长空闲间隔，而不是整个响应的总时长。
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| {
            format!(
                "{}: {e}",
                t(
                    "HTTP 客户端初始化失败",
                    "Failed to initialize the HTTP client"
                )
            )
        })?;
    let url = format!(
        "{}/chat/completions",
        provider.base_url.trim_end_matches('/')
    );

    spawn_metric_snapshot(app, &host);

    let mut history = agents.history(&host.id, &req.conversation_id);
    // 已提交的压缩记忆作为本轮工作副本；循环里的摘要尝试只改副本，
    // 结束时与历史一起经租约原子写回
    let conv_memory = agents.memory(&host.id, &req.conversation_id);
    // 上次对话被中断时历史里可能留下没有 tool 结果的 assistant.tool_calls，
    // 先补齐占位结果，否则 OpenAI 兼容平台会直接拒绝本次请求（400）
    repair_dangling_tool_calls(&mut history);
    let system = system_prompt(&host, &provider, &model, req.permission_mode);
    refresh_system_prompt(&mut history, system.clone());
    // 有图片时 user.content 组为 OpenAI 多模态数组（text + image_url 块），
    // 否则保持纯文本不变，避免对不支持数组 content 的平台引入兼容问题。
    let user_msg = serde_json::json!({
        "role": "user",
        "content": user_content(&req.message, &req.images),
    });
    history.push(user_msg.clone());
    // 用户消息立即同步进对话并落库：切换 / 重启后能看到对话标题与进行中的提问
    lease.record_user_message(db, &system, &user_msg, &req.message);

    let russh = app.state::<RusshManager>();
    let mut run = AgentRun::new(
        RunCtx {
            app,
            client: &client,
            url: &url,
            api_key: &api_key,
            model: &model,
            context_window,
            host: &host,
            session_id: req.session_id,
            conversation_id: &req.conversation_id,
            permission_mode: req.permission_mode,
            danger_rules: &danger_rules,
            db,
            russh: &russh,
            agents,
            lease: &lease,
        },
        rx,
        history,
        conv_memory,
    );
    let outcome = run.run().await;
    let (history, run_memory) = run.into_state();
    lease.commit_run(db, history, run_memory);
    outcome
}

/// 图片附件校验：模型需开启「支持图片」；data URL 形式 + 条数/体积上限，
/// 防止异常大附件直接把上下文打满或触发平台体积限制。
fn validate_images(images: &[String], supports_vision: bool) -> Result<(), String> {
    if images.is_empty() {
        return Ok(());
    }
    if !supports_vision {
        return Err(t(
            "当前模型未开启「支持图片」，请在 AI 配置中勾选该模型的图片能力后再试",
            "Image support is not enabled for the current model; enable it for this model in AI settings and try again",
        )
        .to_string());
    }
    if images.len() > MAX_IMAGES_PER_MESSAGE {
        return Err(if is_en() {
            format!("At most {MAX_IMAGES_PER_MESSAGE} images per message")
        } else {
            format!("一次最多附带 {MAX_IMAGES_PER_MESSAGE} 张图片")
        });
    }
    if images.iter().any(|i| !i.starts_with("data:image/")) {
        return Err(t(
            "图片格式无效：仅支持 data:image/* 形式",
            "Invalid image format: only data:image/* is supported",
        )
        .to_string());
    }
    if images.iter().any(|i| i.len() > MAX_IMAGE_DATA_URL_CHARS) {
        return Err(t(
            "单张图片过大（超过约 5MB），请压缩后再发送",
            "An image is too large (over ~5MB); compress it before sending",
        )
        .to_string());
    }
    Ok(())
}

/// 构造 user 消息的 content：有图片时组为 OpenAI 多模态数组（text + image_url 块），
/// 否则保持纯文本不变，避免对不支持数组 content 的平台引入兼容问题。
fn user_content(message: &str, images: &[String]) -> serde_json::Value {
    if images.is_empty() {
        return serde_json::json!(message);
    }
    let mut parts: Vec<serde_json::Value> = Vec::with_capacity(images.len() + 1);
    if !message.trim().is_empty() {
        parts.push(serde_json::json!({"type": "text", "text": message}));
    }
    for url in images {
        parts.push(serde_json::json!({
            "type": "image_url",
            "image_url": {"url": url},
        }));
    }
    serde_json::json!(parts)
}

/// 把系统提示词写进历史：首条是 system 则替换内容（会话中途切换平台/模型时，
/// 同步刷新系统提示词中的身份描述），否则补到最前（兼容缺失系统提示的持久化历史）。
fn refresh_system_prompt(history: &mut Vec<serde_json::Value>, system: String) {
    if history
        .first()
        .and_then(|first| first.get("role"))
        .and_then(|role| role.as_str())
        == Some("system")
    {
        history[0]["content"] = serde_json::json!(system);
    } else {
        history.insert(
            0,
            serde_json::json!({
                "role": "system",
                "content": system,
            }),
        );
    }
}

/// 后台静默采集一份主机快照写入历史指标，让趋势数据随对话自然累积。
/// 不阻塞首个模型请求，失败也不影响对话。
fn spawn_metric_snapshot(app: &AppHandle, host: &Host) {
    let app = app.clone();
    let host = host.clone();
    tauri::async_runtime::spawn(async move {
        let russh = app.state::<RusshManager>();
        let db = app.state::<Arc<Db>>();
        if let Ok(snap) = crate::monitor::collect_russh(&host, &russh).await {
            let _ = crate::monitor::save_metric(&db, &host.id, &snap, "agent");
        }
    });
}

#[tauri::command]
pub fn agent_approve(
    agents: State<'_, AgentManager>,
    conversation_id: String,
    tool_call_id: String,
    allow: bool,
) -> Result<(), String> {
    let tx = agents.control_sender(&conversation_id).ok_or_else(|| {
        t(
            "当前没有等待审批的工具调用",
            "No tool call is waiting for approval",
        )
        .to_string()
    })?;
    tx.try_send(Control::Approve {
        tool_call_id,
        allow,
    })
    .map_err(|_| t("会话已结束", "The session has ended").to_string())
}

/// 工具轮次达到上限后，用户确认是否继续执行下一批。
#[tauri::command]
pub fn agent_continue(
    agents: State<'_, AgentManager>,
    conversation_id: String,
    allow: bool,
) -> Result<(), String> {
    let tx = agents.control_sender(&conversation_id).ok_or_else(|| {
        t(
            "当前没有等待继续确认的会话",
            "No session is waiting for a continue confirmation",
        )
        .to_string()
    })?;
    tx.try_send(Control::Continue { allow })
        .map_err(|_| t("会话已结束", "The session has ended").to_string())
}

#[tauri::command]
pub fn agent_cancel(
    agents: State<'_, AgentManager>,
    conversation_id: String,
) -> Result<(), String> {
    if let Some(tx) = agents.control_sender(&conversation_id) {
        let _ = tx.try_send(Control::Cancel);
    }
    Ok(())
}

#[tauri::command]
pub fn list_conversations(
    db: State<'_, Arc<Db>>,
    agents: State<'_, AgentManager>,
    host_id: String,
) -> Result<Vec<ConversationSummary>, String> {
    agents.list_conversations(&db, &host_id)
}

#[tauri::command]
pub fn create_conversation(
    db: State<'_, Arc<Db>>,
    agents: State<'_, AgentManager>,
    host_id: String,
) -> Result<ConversationSummary, String> {
    agents.create_conversation(&db, &host_id)
}

#[tauri::command]
pub fn delete_conversation(
    db: State<'_, Arc<Db>>,
    agents: State<'_, AgentManager>,
    host_id: String,
    conversation_id: String,
) -> Result<(), String> {
    agents.delete_conversation(&db, &host_id, &conversation_id)
}

#[tauri::command]
pub fn get_conversation_state(
    db: State<'_, Arc<Db>>,
    agents: State<'_, AgentManager>,
    host_id: String,
    conversation_id: String,
) -> Result<ConversationState, String> {
    agents.conversation_state(&db, &host_id, &conversation_id)
}

/// 把多模态数组 content 拆成纯文本 + 图片列表，供前端恢复气泡展示。
/// 纯字符串 content 原样返回；tool 消息经 display_text 展示投影
/// （与 ai:tool 事件同一口径）：正常路径下 tool 消息已是有界预览，
/// 但归档失败时历史里保留完整捕获，展示层必须再压一道，
/// 避免把多 MB 文本塞进 IPC/气泡。
fn history_entry_for_display(mut msg: serde_json::Value) -> serde_json::Value {
    if msg["role"].as_str() == Some("tool") {
        if let Some(text) = msg["content"].as_str() {
            if text.chars().count() > context_policy::TOOL_DISPLAY_MAX_CHARS {
                msg["content"] = serde_json::json!(archive::display_text(text));
            }
        }
        return msg;
    }
    let Some(parts) = msg["content"].as_array() else {
        return msg;
    };
    let mut texts: Vec<String> = Vec::new();
    let mut images: Vec<serde_json::Value> = Vec::new();
    for part in parts {
        match part["type"].as_str() {
            Some("text") => {
                if let Some(t) = part["text"].as_str() {
                    texts.push(t.to_string());
                }
            }
            Some("image_url") => {
                if let Some(url) = part["image_url"]["url"].as_str() {
                    images.push(serde_json::json!(url));
                }
            }
            _ => {}
        }
    }
    msg["content"] = serde_json::json!(texts.join("\n\n"));
    if !images.is_empty() {
        msg["images"] = serde_json::json!(images);
    }
    msg
}

/// 不发送模型请求，仅按该对话当前完整历史 + 指定模型窗口估算发送视图用量。
/// 用于切换模型/打开对话时立即刷新进度条，避免显示上一个模型的旧数据。
#[tauri::command]
pub fn get_context_usage(
    db: State<'_, Arc<Db>>,
    agents: State<'_, AgentManager>,
    host_id: String,
    conversation_id: String,
    session_id: u32,
    context_window: u32,
    model: String,
) -> Result<ContextUsage, String> {
    agents.ensure_conversation_loaded(&db, &host_id, &conversation_id)?;
    let history = agents.history(&host_id, &conversation_id);
    let plan_block = agents.plan_block(&host_id, &conversation_id);
    let conv_memory = agents.memory(&host_id, &conversation_id);
    let tools = tools_schema();
    // 校准系数同时参与预算判定与展示折算，保证「圆环显示」与「压缩时机」一致
    let factor = agents.calibration_factor(&model);
    let view = build_context_view(
        &history,
        plan_block.as_deref(),
        &tools,
        context_window,
        session_id,
        factor,
        Some(&conv_memory),
    )?;
    let mut usage = view.usage.calibrated(factor);
    usage.conversation_id = conversation_id;
    Ok(usage)
}

/// 单个工具审批的等待上限（秒），超时按拒绝处理，不终止会话
const APPROVAL_TIMEOUT_SECS: u64 = 600;

/// 同主机新会话等待上一个 agent 循环释放登记的上限（秒）
const ACTIVE_WAIT_SECS: u64 = 10;

/// 单条用户消息最多附带的图片数。
const MAX_IMAGES_PER_MESSAGE: usize = 6;

/// 单张图片 data URL 的最大字符数（约 5MB 二进制 → 6.7MB base64）。
const MAX_IMAGE_DATA_URL_CHARS: usize = 7_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDb {
        db: Db,
    }

    impl TestDb {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "buffterm-agent-test-{}.sqlite",
                uuid::Uuid::new_v4()
            ));
            TestDb {
                db: Db::open(&path).unwrap(),
            }
        }
    }

    fn new_conversation(agents: &AgentManager, db: &Db, host_id: &str) -> String {
        agents.create_conversation(db, host_id).unwrap().id
    }

    #[test]
    fn run_lease_is_exclusive_per_host() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let c1 = new_conversation(&agents, &t.db, "h1");
        let c2 = new_conversation(&agents, &t.db, "h1");
        let (lease, _rx) = agents
            .try_acquire_run("h1", &c1)
            .unwrap()
            .expect("首次登记应成功");
        assert!(
            agents.try_acquire_run("h1", &c2).unwrap().is_none(),
            "同主机第二个对话应被拒绝"
        );
        // 不同主机互不影响
        let h2 = new_conversation(&agents, &t.db, "h2");
        assert!(agents.try_acquire_run("h2", &h2).unwrap().is_some());
        drop(lease);
        assert!(
            agents.try_acquire_run("h1", &c2).unwrap().is_some(),
            "释放后应能重新登记"
        );
    }

    #[test]
    fn run_lease_requires_existing_conversation() {
        let agents = AgentManager::default();
        assert!(agents.try_acquire_run("h1", "missing").is_err());
    }

    #[test]
    fn control_sender_follows_run_lease() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        let (lease, _rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
        assert!(agents.control_sender(&conv).is_some());
        assert!(agents.control_sender("other").is_none());
        drop(lease);
        assert!(agents.control_sender(&conv).is_none());
    }

    #[test]
    fn reset_host_cancels_run_and_voids_its_writes() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        let (lease, mut rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
        assert!(lease.commit_run(
            &t.db,
            vec![serde_json::json!({
                "role": "user",
                "content": "a"
            })],
            memory::ContextMemory::default()
        ));
        assert_eq!(
            agents.history("h1", &conv),
            vec![serde_json::json!({"role": "user", "content": "a"})]
        );
        agents.reset_host("h1");
        assert!(matches!(rx.try_recv(), Ok(Control::Cancel)));
        // reset 之后旧租约的写回全部被拒
        assert!(!lease.commit_run(
            &t.db,
            vec![serde_json::json!({
                "role": "user",
                "content": "b"
            })],
            memory::ContextMemory::default()
        ));
        assert!(agents.history("h1", &conv).is_empty());
        assert!(!lease.set_plan(
            &t.db,
            TaskPlan {
                goal: "x".to_string(),
                ..Default::default()
            }
        ));
        assert!(agents.plan("h1", &conv).is_none());
    }

    #[test]
    fn reset_host_clears_idle_conversation() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        {
            let (lease, _rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
            assert!(lease.commit_run(
                &t.db,
                vec![serde_json::json!({
                    "role": "user",
                    "content": "a"
                })],
                memory::ContextMemory::default()
            ));
            assert!(lease.set_plan(
                &t.db,
                TaskPlan {
                    goal: "x".to_string(),
                    ..Default::default()
                }
            ));
        }
        agents.reset_host("h1");
        assert!(agents.history("h1", &conv).is_empty());
        assert!(agents.plan("h1", &conv).is_none());
        // 重建对话后新一轮对话照常写回
        let fresh = new_conversation(&agents, &t.db, "h1");
        let (lease, _rx) = agents.try_acquire_run("h1", &fresh).unwrap().unwrap();
        assert!(lease.commit_run(
            &t.db,
            vec![serde_json::json!({
                "role": "user",
                "content": "b"
            })],
            memory::ContextMemory::default()
        ));
        assert_eq!(agents.history("h1", &fresh).len(), 1);
    }

    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(fut)
    }

    /// reset 作废旧租约的同时把归档与压缩记忆整体换掉：
    /// 新对话拿到新归档实例，旧引用、旧检查点、旧历史写回全部失效。
    #[test]
    fn reset_host_replaces_archive_and_memory() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        let (old_lease, _rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
        let old_archive = old_lease.archive.clone();
        let saved = block_on(old_archive.save("old capture".to_string())).unwrap();
        let mem = memory::ContextMemory {
            compacted_through: 4,
            ..Default::default()
        };
        assert!(old_lease.commit_run(
            &t.db,
            vec![serde_json::json!({"role": "user", "content": "a"})],
            mem
        ));

        agents.reset_host("h1");
        // 旧对话已被清空，旧租约写回被拒
        assert!(!old_lease.commit_run(
            &t.db,
            vec![serde_json::json!({"role": "user", "content": "b"})],
            memory::ContextMemory::default()
        ));
        assert!(!old_lease.set_plan(
            &t.db,
            TaskPlan {
                goal: "x".to_string(),
                ..Default::default()
            }
        ));
        drop(old_lease);

        let fresh = new_conversation(&agents, &t.db, "h1");
        assert_eq!(agents.memory("h1", &fresh).compacted_through, 0);

        let (new_lease, _rx) = agents.try_acquire_run("h1", &fresh).unwrap().unwrap();
        assert!(
            !Arc::ptr_eq(&old_archive, &new_lease.archive),
            "reset 后新对话必须拿到全新归档"
        );
        // 旧 output:<id> 引用对新对话归档不可见（reset 后引用即过期）
        assert!(block_on(new_lease.archive.read(&saved.reference, 0, 10)).is_err());
    }

    #[test]
    fn commit_prunes_old_images_to_bound_memory() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        let (lease, _rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
        let mut history = Vec::new();
        for i in 0..15 {
            history.push(serde_json::json!({
                "role": "user",
                "content": [
                    {"type": "text", "text": format!("msg {i}")},
                    {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{i}")}}
                ]
            }));
        }
        let memory = memory::ContextMemory::default();
        assert!(lease.commit_run(&t.db, history, memory));
        let saved = agents.history("h1", &conv);
        let images = saved
            .iter()
            .filter_map(|m| m["content"].as_array())
            .flatten()
            .filter(|p| p["type"] == "image_url")
            .count();
        let placeholders = saved
            .iter()
            .filter_map(|m| m["content"].as_array())
            .flatten()
            .filter(|p| p["type"] == "text" && p["text"].as_str().is_some_and(|t| t.contains("较早的图片")))
            .count();
        assert_eq!(images, MAX_RETAINED_IMAGES);
        assert_eq!(placeholders, 3);
    }

    #[test]
    fn calibration_ema_converges_and_clamps() {
        let agents = AgentManager::default();
        agents.update_calibration("m", 200, 100);
        assert!(agents.calibration_factor("m") > 1.0);
        for _ in 0..30 {
            agents.update_calibration("m", 200, 100);
        }
        assert!((agents.calibration_factor("m") - 2.0).abs() < 0.05);
        agents.update_calibration("m", 100_000, 1);
        assert!(agents.calibration_factor("m") <= 4.0);
    }

    /* ---------- 对话持久化 / 历史列表 / 实时快照 ---------- */

    #[test]
    fn conversation_title_uses_first_line_and_truncates() {
        assert_eq!(conversation_title("\n  修复 nginx 配置\n第二行"), "修复 nginx 配置");
        assert_eq!(conversation_title("   "), "");
        let long = "字".repeat(60);
        let title = conversation_title(&long);
        assert_eq!(title.chars().count(), 49);
        assert!(title.ends_with('…'));
    }

    #[test]
    fn conversations_persist_and_restore_from_db() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        let (lease, _rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
        let user = serde_json::json!({"role": "user", "content": "部署 nginx"});
        assert!(lease.record_user_message(&t.db, "sys", &user, "部署 nginx"));
        assert!(lease.push_history_message(
            serde_json::json!({"role": "assistant", "content": "好的"}),
            true
        ));
        let plan = TaskPlan {
            goal: "部署 nginx".to_string(),
            ..Default::default()
        };
        assert!(lease.set_plan(&t.db, plan.clone()));
        let history = agents.history("h1", &conv);
        assert!(lease.commit_run(&t.db, history, memory::ContextMemory::default()));
        drop(lease);

        // 空对话不出现在历史列表里
        let _empty = new_conversation(&agents, &t.db, "h1");

        // 模拟重启：新 AgentManager 从数据库恢复
        let restored = AgentManager::default();
        let list = restored.list_conversations(&t.db, "h1").unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, conv);
        assert_eq!(list[0].title, "部署 nginx");
        assert!(!list[0].running);

        let state = restored.conversation_state(&t.db, "h1", &conv).unwrap();
        assert_eq!(state.title, "部署 nginx");
        assert!(!state.running);
        assert!(state.live.is_none());
        assert_eq!(state.history.len(), 3);
        assert_eq!(state.history[0]["role"], "system");
        assert_eq!(state.history[0]["content"], "sys");
        assert_eq!(state.history[2]["content"], "好的");
        let restored_plan = restored.plan("h1", &conv).expect("台账应随对话恢复");
        assert_eq!(restored_plan.goal, plan.goal);

        // 主机不匹配时拒绝读取
        assert!(restored.conversation_state(&t.db, "h2", &conv).is_err());
    }

    #[test]
    fn delete_conversation_cancels_run_and_removes_record() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        let (lease, mut rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
        let user = serde_json::json!({"role": "user", "content": "跑个长任务"});
        assert!(lease.record_user_message(&t.db, "sys", &user, "跑个长任务"));
        assert!(agents.delete_conversation(&t.db, "h1", &conv).is_ok());
        assert!(matches!(rx.try_recv(), Ok(Control::Cancel)));
        // 删除后旧循环的写回被拒，数据库行也已移除
        assert!(!lease.commit_run(
            &t.db,
            vec![serde_json::json!({"role": "user", "content": "x"})],
            memory::ContextMemory::default()
        ));
        assert!(t.db.get_ai_conversation(&conv).unwrap().is_none());
        assert!(agents.list_conversations(&t.db, "h1").unwrap().is_empty());
        // 删除后既不能读到状态，也不会被重新载入成僵尸对话
        assert!(agents.conversation_state(&t.db, "h1", &conv).is_err());
        assert!(agents.history("h1", &conv).is_empty());
    }

    #[test]
    fn acquire_run_rejects_when_other_live_conversation_running() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv_a = new_conversation(&agents, &t.db, "h1");
        let conv_b = new_conversation(&agents, &t.db, "h1");
        let (_lease, _rx) = agents.try_acquire_run("h1", &conv_a).unwrap().unwrap();
        // 另一个仍在的对话正在运行：立即报占用，不等待
        let out = block_on(agents.acquire_run("h1", &conv_b));
        assert!(out.unwrap().is_none());
    }

    #[test]
    fn acquire_run_waits_for_deleted_running_conversation() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv_a = new_conversation(&agents, &t.db, "h1");
        let (lease, _rx) = agents.try_acquire_run("h1", &conv_a).unwrap().unwrap();
        agents.delete_conversation(&t.db, "h1", &conv_a).unwrap();
        let conv_b = new_conversation(&agents, &t.db, "h1");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let acquire = agents.acquire_run("h1", &conv_b);
            let release = async {
                tokio::time::sleep(Duration::from_millis(150)).await;
                drop(lease);
            };
            let (result, _) = tokio::join!(acquire, release);
            assert!(
                result.unwrap().is_some(),
                "被删除对话的旧循环释放后，新对话应能正常接管"
            );
        });
    }

    #[test]
    fn live_snapshot_tracks_streaming_pending_tools_and_rounds() {
        let t = TestDb::new();
        let agents = AgentManager::default();
        let conv = new_conversation(&agents, &t.db, "h1");
        let (lease, _rx) = agents.try_acquire_run("h1", &conv).unwrap().unwrap();
        let user = serde_json::json!({"role": "user", "content": "查一下磁盘"});
        assert!(lease.record_user_message(&t.db, "sys", &user, "查一下磁盘"));
        lease.push_streaming("正在");
        lease.push_streaming("检查");
        lease.live_tool_request(
            "c1",
            "exec_command",
            &serde_json::json!({"command": "df -h"}),
            "需要审批",
            APPROVAL_TIMEOUT_SECS,
        );
        lease.live_set_rounds(Some(LiveRoundsView {
            rounds_done: 5,
            batch: 5,
            timeout_secs: APPROVAL_TIMEOUT_SECS,
        }));

        let state = agents.conversation_state(&t.db, "h1", &conv).unwrap();
        assert!(state.running);
        assert_eq!(state.history.len(), 2);
        let live = state.live.expect("运行中应返回实时快照");
        assert_eq!(live.seq, 4);
        assert_eq!(live.streaming, "正在检查");
        assert_eq!(live.pending_tools.len(), 1);
        assert_eq!(live.pending_tools[0].state, ToolState::Request);
        assert_eq!(live.pending_tools[0].reason.as_deref(), Some("需要审批"));
        assert!(live.pending_tools[0].requested_at_ms > 0);
        assert_eq!(live.rounds.as_ref().map(|r| r.rounds_done), Some(5));

        // 助手消息落盘后流式缓冲清空；工具执行 / 结束、轮次确认解除同步更新
        assert!(lease.push_history_message(
            serde_json::json!({"role": "assistant", "content": "正在检查"}),
            true
        ));
        lease.live_tool_running("c1", "exec_command", &serde_json::json!({"command": "df -h"}));
        lease.live_set_rounds(None);
        let state = agents.conversation_state(&t.db, "h1", &conv).unwrap();
        let live = state.live.expect("仍在运行");
        assert_eq!(live.seq, 6);
        assert!(live.streaming.is_empty());
        assert_eq!(live.pending_tools[0].state, ToolState::Running);
        assert!(live.rounds.is_none());

        lease.live_tool_finished("c1");
        let state = agents.conversation_state(&t.db, "h1", &conv).unwrap();
        assert!(state.live.unwrap().pending_tools.is_empty());
    }
}
