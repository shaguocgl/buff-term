export interface Host {
  id: string;
  name: string;
  address: string;
  port: number;
  username: string;
  auth_type: 'key' | 'password';
  key_path?: string | null;
  notes?: string | null;
  created_at: number;
}

export interface HostInput {
  name: string;
  address: string;
  port: number;
  username: string;
  auth_type: 'key' | 'password';
  key_path?: string;
  notes?: string;
}

export interface ImportResult {
  /** 本次导入（dryRun 预览时表示「将要导入」）的主机数 */
  imported: number;
  /** 因与已有主机重名而跳过的主机数 */
  skipped: number;
  /** 因通配规则或空 Host 行被忽略的规则块数 */
  ignored: number;
}

export interface AiProvider {
  id: string;
  name: string;
  base_url: string;
  protocol: string;
  enabled: boolean;
  created_at: number;
  models: AiModel[];
}

export interface AiModel {
  id: string;
  label: string;
  model: string;
  is_active: boolean;
  /** 该模型支持的上下文窗口（token），由用户在 AI 配置中填写 */
  context_window: number;
  /** 该模型是否支持图片输入（多模态），由用户在 AI 配置中勾选 */
  supports_vision: boolean;
}

export interface AiModelInput {
  label: string;
  model: string;
  is_active?: boolean;
  /** 该模型支持的上下文窗口（token），必填 */
  context_window: number;
  /** 该模型是否支持图片输入（多模态） */
  supports_vision?: boolean;
}

export interface AiProviderInput {
  name: string;
  base_url: string;
  protocol?: string;
  enabled?: boolean;
  models: AiModelInput[];
  api_key?: string;
}

export interface TestResult {
  ok: boolean;
  message: string;
}

export interface RemoteAiModel {
  id: string;
  owned_by?: string | null;
}

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  release_found: boolean;
}

/** 启动计数与 Star 引导状态（recordLaunch 返回） */
export interface LaunchState {
  /** 本机累计启动次数（含本次） */
  launches: number;
  /** 本次启动是否应展示 GitHub Star 引导弹窗 */
  show_star_prompt: boolean;
}

export interface AiRule {
  id: string;
  pattern: string;
  enabled: boolean;
  created_at: number;
}

/** AI Agent 的结构化任务台账，跨上下文压缩窗口保留。 */
export interface TaskPlan {
  goal: string;
  constraints: string[];
  completed: string[];
  pending: string[];
  failed: string[];
  current_step: string;
  updated_at: number;
}

export type CompressionStrategy =
  | 'none'
  | 'extractive'
  | 'llm_summary'
  | 'reactive_reduce'
  | 'hard_reset';

/** 每次模型调用前的上下文用量与压缩状态。 */
export interface ContextUsage {
  session_id: number;
  /** 所属对话 id（事件路由用） */
  conversation_id: string;
  /** 本次真正发送给模型的视图估算（含压缩后） */
  used_tokens: number;
  /** 当前完整历史（未压缩）的估算，用于说明“历史已经有多大” */
  history_tokens: number;
  budget_tokens: number;
  window_tokens: number;
  compressed_rounds: number;
  strategy: CompressionStrategy;
  estimated: boolean;
  /** 估算值是否已用平台实测值校准过 */
  calibrated: boolean;
  warning?: string | null;
}

export interface AuditLog {
  id: string;
  ts: number;
  session_id: number | null;
  host_id: string;
  host_label: string;
  tool_name: string;
  /** 操作来源：agent（AI Agent）/ guard（终端防护）/ mcp（MCP 服务）/ remediation（修复执行） */
  source: string;
  summary: string;
  permission_mode: string;
  approval: string;
  status: string;
  result: string | null;
  duration_ms: number | null;
}

export interface DiskInfo {
  /** 挂载点 */
  mount: string;
  /** 文件系统/设备名 */
  fs: string;
  /** 人类可读总容量，如 "40G" */
  total: string;
  /** 人类可读已用量 */
  used: string;
  /** 总容量（KB），供磁盘卡片头部汇总 */
  total_kb: number;
  /** 已用容量（KB） */
  used_kb: number;
  /** 使用率 0-100 */
  percent: number;
}

export interface MemInfo {
  total_mb: number;
  used_mb: number;
  percent: number;
}

export interface TopProc {
  user: string;
  cpu: string;
  mem: string;
  cmd: string;
}

/** 单块物理网卡的累计收发字节数（自系统启动起） */
export interface NetIface {
  name: string;
  rx_bytes: number;
  tx_bytes: number;
}

/** 网络流量：rx/tx 为所有物理网卡累计值之和，ifaces 为逐网卡明细 */
export interface NetInfo {
  rx_bytes: number;
  tx_bytes: number;
  ifaces: NetIface[];
}

export interface MonitorSnapshot {
  ts: number;
  host_label: string;
  load: string;
  cpu_percent: number;
  mem: MemInfo;
  swap: MemInfo;
  disks: DiskInfo[];
  net: NetInfo;
  /** 按 CPU 排序的 TOP10 进程 */
  top_cpu: TopProc[];
  /** 按内存排序的 TOP10 进程 */
  top_mem: TopProc[];
}

/** 服务器静态信息：面板打开时一次性采集，不随 5s 轮询刷新 */
export interface HostInfo {
  /** 主机名 */
  hostname: string;
  /** 系统发行版名，如 Ubuntu 24.04.2 LTS */
  os: string;
  /** 内核版本 */
  kernel: string;
  /** CPU 架构，如 x86_64 */
  arch: string;
  /** CPU 型号 */
  cpu_model: string;
  /** 物理核心数（Socket × 每 socket 核数），取不到时=线程数 */
  cores: number;
  /** 逻辑线程数（vCPU） */
  threads: number;
  /** 内存总大小（MB） */
  mem_total_mb: number;
  /** 系统已运行秒数 */
  uptime_secs: number;
  /** 服务器出口公网 IP，获取失败为空串 */
  public_ip: string;
  /** 国家 / 城市，如「美国 · 洛杉矶」，获取失败为空串 */
  location: string;
}

/** 历史指标点（host_metrics 表的精简投影，供监控面板趋势图回填） */
export interface HostMetricPoint {
  ts: number;
  cpu_percent: number;
  mem_percent: number;
}

/** 后台采集的内存历史点（面板打开 5 秒 / 后台静默 30 秒粒度，连接后持续累积，最多保留最近 30 分钟） */
export interface MonitorPoint {
  /** Unix 秒级时间戳 */
  ts: number;
  /** CPU 使用率（%） */
  cpu: number;
  /** 内存使用率（%） */
  mem: number;
  /** 物理网卡累计接收字节数（与相邻点差分得到实时速率） */
  rx: number;
  /** 物理网卡累计发送字节数（与相邻点差分得到实时速率） */
  tx: number;
}

/** 主机监控实时状态：面板打开时一次性读取，立即回显最近快照与连接以来的趋势 */
export interface MonitorState {
  /** 最近一次成功采集的快照（后台采集尚未完成或全部失败时为空） */
  latest: MonitorSnapshot | null;
  /** 连接以来的历史点（最近 30 分钟） */
  points: MonitorPoint[];
  /** 最近一次采集错误（成功后自动清除），无快照时用于提示原因 */
  error: string | null;
}

export interface AlertSettings {
  smtp_host?: string | null;
  smtp_port?: number | null;
  smtp_username?: string | null;
  smtp_password?: string | null;
  /** 后端只告知是否已保存密码，密码本身不回传渲染进程 */
  smtp_password_set?: boolean;
  smtp_from?: string | null;
  smtp_to?: string | null;
  smtp_tls?: string | null;
  /** 机器人类型：钉钉 / 企微 / 飞书 / 通用 JSON */
  webhook_kind?:
    | 'dingtalk'
    | 'wecom'
    | 'feishu'
    | 'slack'
    | 'discord'
    | 'googlechat'
    | 'teams'
    | 'generic'
    | null;
  webhook_url?: string | null;
  /** 钉钉加签密钥；与 SMTP 密码一样单独加密存储，不回传渲染进程 */
  webhook_secret?: string | null;
  webhook_secret_set?: boolean;
}

/** 值守模式：client = buffTerm 在线时守护；server = 服务器常驻 systemd 守护 */
export type GuardMode = 'client' | 'server';

export interface GuardHost {
  host_id: string;
  mode: GuardMode;
}

/** 值守（实时守护）配置：本地判定阈值，事件触发时才 AI 快诊与通知 */
export interface GuardSettings {
  enabled: boolean;
  hosts: GuardHost[];
  cpu_enabled: boolean;
  cpu_percent: number;
  mem_enabled: boolean;
  mem_percent: number;
  disk_enabled: boolean;
  disk_percent: number;
  ssh_fail_enabled: boolean;
  ssh_fail_per_min: number;
  conns_enabled: boolean;
  conns_threshold: number;
  /** 每核负载（load1 ÷ 核数） */
  load_enabled: boolean;
  load_per_core: number;
  /** inode 使用率 */
  inode_enabled: boolean;
  inode_percent: number;
  /** 内核 OOM / oom-kill 事件 */
  oom_enabled: boolean;
  /** 新增 systemd 失败单元 */
  units_enabled: boolean;
  /** 服务存活探测 */
  svc_enabled: boolean;
  svc_procs: string[];
  svc_ports: number[];
  /** 资源类阈值需要持续多少秒才判定为事件 */
  duration_secs: number;
  cooldown_minutes: number;
}

export interface GuardHostStatus {
  host_id: string;
  mode: GuardMode;
  running: boolean;
  last_sample_at: number;
  last_event_at: number;
  error?: string | null;
}

export interface McpService {
  enabled: boolean;
  host_ids: string[];
  permission_mode: 'readonly' | 'confirm' | 'allow';
  token?: string | null;
  /** 是否已生成 token；token 本身默认不回传，需点“显示”再取 */
  token_set?: boolean;
  port?: number | null;
  updated_at: number;
  running: boolean;
}

export interface McpServiceInput {
  enabled: boolean;
  host_ids: string[];
  permission_mode: McpService['permission_mode'];
}

export interface McpRule {
  id: string;
  pattern: string;
  enabled: boolean;
  created_at: number;
}

export interface TerminalRule {
  id: string;
  pattern: string;
  enabled: boolean;
  builtin: boolean;
  created_at: number;
}

export interface TerminalGuardSettings {
  enabled: boolean;
  timeout_secs: number;
}

export interface TerminalGuardApproval {
  session_id: number;
  request_id: string;
  host_label: string;
  command: string;
  matched_patterns: string[];
  /** 审批倒计时秒数，超时按拒绝处理 */
  timeout_secs: number;
}

export interface McpApprovalRequest {
  request_id: string;
  host: string;
  host_label: string;
  command: string;
  /** 审批倒计时秒数，超时按拒绝处理 */
  timeout_secs?: number;
}

export interface HostKeyConfirmRequest {
  key: string;
  host: string;
  port: string;
  fingerprint: string;
  key_type: string;
}

export type InspectionStatus =
  | 'running'
  | 'success'
  | 'failed'
  | 'cancelled';

export type InspectionRiskLevel = 'low' | 'medium' | 'high' | 'unknown';

export interface InspectionReport {
  id: string;
  host_id: string;
  host_label: string;
  provider_id: string;
  provider_name: string;
  model: string;
  status: InspectionStatus;
  risk_level: InspectionRiskLevel;
  summary: string;
  markdown: string;
  html: string;
  email_sent: boolean;
  webhook_sent: boolean;
  /** 触发来源：手动点击 / 智能值守定时 */
  source: 'manual' | 'watch';
  /** 静默原因：低于分级阈值 / 冷却窗口内；null 表示已走通知流程 */
  notify_skip: 'below_threshold' | 'cooldown' | null;
  error: string | null;
  created_at: number;
  finished_at: number | null;
  duration_ms: number | null;
}

export interface InspectionProgressPayload {
  report_id: string;
  phase: 'collect' | 'analyze' | 'exec' | 'render' | 'notify';
  message: string;
}

export interface InspectionDonePayload {
  report_id: string;
  status: InspectionStatus;
}

export interface InspectionErrorPayload {
  report_id: string;
  message: string;
}

export type RemediationStatus =
  | 'draft'
  | 'planning'
  | 'plan_ready'
  | 'executing'
  | 'success'
  | 'failed'
  | 'cancelled';

export type RemediationStepStatus = 'pending' | 'running' | 'success' | 'error';

export interface RemediationStep {
  id: string;
  description: string;
  command: string;
  timeout_secs: number;
  dangerous: boolean;
  status: RemediationStepStatus;
  output: string | null;
}

export interface RemediationStepInput {
  description: string;
  command: string;
  timeout_secs: number;
}

export interface Remediation {
  id: string;
  report_id: string;
  host_id: string;
  host_label: string;
  provider_id: string;
  provider_name: string;
  model: string;
  intervention: string;
  plan_markdown: string;
  steps: RemediationStep[];
  status: RemediationStatus;
  error: string | null;
  created_at: number;
  started_at: number | null;
  finished_at: number | null;
  duration_ms: number | null;
}

export interface RemediationProgressPayload {
  remediation_id: string;
  phase: 'planning' | 'step_start' | 'step_success' | 'step_error';
  message: string;
  step_index?: number | null;
  total?: number | null;
}

export interface RemediationDonePayload {
  remediation_id: string;
  status: RemediationStatus;
}

export interface SftpEntry {
  name: string;
  is_dir: boolean;
  is_symlink: boolean;
  size: number;
  mtime: number;
  perms: string;
  user: string;
  group: string;
  /** 命中敏感路径规则：删除/重命名前需要更明确的确认 */
  sensitive: boolean;
}

/** 目录上传预检结果：数量统计、敏感目标与远端同名目录占用情况 */
export interface SftpUploadDirPlan {
  /** 待上传的常规文件数 */
  files: number;
  /** 待创建的目录数（不含上传根目录） */
  dirs: number;
  /** 待上传文件总字节数（进度条总量） */
  total_bytes: number;
  /** 被跳过的符号链接/非常规文件/敏感本地路径数量 */
  skipped: number;
  /** 任一目标路径命中敏感规则，需要用户确认 */
  sensitive: boolean;
  /** 远端同名目录已存在，将合并覆盖 */
  target_exists: boolean;
  /** 远端同名路径是文件，无法作为目录上传 */
  target_is_file: boolean;
}

/** 目录下载预检结果：数量统计、敏感目标与跳过项 */
export interface SftpDownloadDirPlan {
  /** 待下载的常规文件数 */
  files: number;
  /** 待创建的本地目录数（不含下载根目录） */
  dirs: number;
  /** 待下载文件总字节数（进度条总量） */
  total_bytes: number;
  /** 被跳过的符号链接/无法在本地保存的条目数量 */
  skipped: number;
  /** 目录内任一目标命中敏感规则，需要用户确认 */
  sensitive: boolean;
}

/** 远端文本文件内容：中间区内置编辑器打开时返回 */
export interface SftpFileContent {
  /** 文件文本内容（UTF-8） */
  content: string;
  /** 文件字节数 */
  size: number;
  /** 最近修改时间（unix 秒），保存时回传用于并发修改检测 */
  mtime: number;
  /** 是否命中敏感路径（保存需二次确认） */
  sensitive: boolean;
}

/** 远端文件保存结果 */
export interface SftpWriteOutcome {
  ok: boolean;
  text: string;
  /** 命中敏感路径且本次未确认：本次未执行写入 */
  requires_confirm: boolean;
  /** 写入后远端文件的 mtime（unix 秒），0 表示未取到 */
  mtime: number;
}

export interface RemediationErrorPayload {
  remediation_id: string;
  message: string;
}

export interface HistoryToolCall {
  id: string;
  type: string;
  function: { name: string; arguments: string };
}

export interface HistoryEntry {
  role: string;
  content?: string;
  /** 多模态 user 消息拆出的图片（data URL），仅 user 角色可能出现 */
  images?: string[];
  tool_calls?: HistoryToolCall[];
  tool_call_id?: string;
}

/** 历史对话列表项 */
export interface ConversationSummary {
  id: string;
  host_id: string;
  title: string;
  /** 毫秒时间戳 */
  created_at: number;
  /** 毫秒时间戳 */
  updated_at: number;
  /** 该对话是否正在运行 */
  running: boolean;
}

/** 运行中对话里等待审批 / 执行中的工具卡片快照 */
export interface PendingToolView {
  tool_call_id: string;
  name: string;
  args: Record<string, unknown>;
  state: 'request' | 'running';
  reason?: string | null;
  timeout_secs?: number | null;
  /** 请求审批时刻（毫秒），用于恢复倒计时 */
  requested_at_ms: number;
}

/** 轮次上限等待继续确认的快照 */
export interface LiveRoundsView {
  rounds_done: number;
  batch: number;
  timeout_secs: number;
}

/** 运行中对话的实时快照（流式正文 / 待处理工具 / 轮次确认） */
export interface LiveSnapshot {
  /** 快照包含到的实时事件序号（前端丢弃序号不大于它的事件，避免与缓冲事件重复） */
  seq: number;
  streaming: string;
  pending_tools: PendingToolView[];
  rounds: LiveRoundsView | null;
}

/** 打开 / 切回某个对话时返回的完整视图 */
export interface ConversationState {
  id: string;
  host_id: string;
  title: string;
  history: HistoryEntry[];
  plan: TaskPlan | null;
  running: boolean;
  live: LiveSnapshot | null;
}
