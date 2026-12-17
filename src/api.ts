import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  readText as clipboardRead,
  writeText as clipboardWrite,
} from '@tauri-apps/plugin-clipboard-manager';
import type {
  AiProvider,
  AiProviderInput,
  AiRule,
  AlertSettings,
  AuditLog,
  ContextUsage,
  ConversationState,
  ConversationSummary,
  Host,
  HostInput,
  ImportResult,
  McpApprovalRequest,
  McpRule,
  McpService,
  McpServiceInput,
  MonitorSnapshot,
  MonitorState,
  HostInfo,
  HostMetricPoint,
  LaunchState,
  RemoteAiModel,
  TerminalGuardApproval,
  TerminalGuardSettings,
  TerminalRule,
  TaskPlan,
  TestResult,
  UpdateInfo,
  GuardSettings,
  GuardHostStatus,
  InspectionReport,
  InspectionProgressPayload,
  InspectionDonePayload,
  InspectionErrorPayload,
  Remediation,
  RemediationProgressPayload,
  RemediationDonePayload,
  RemediationErrorPayload,
  RemediationStepInput,
  SftpEntry,
  SftpFileContent,
  SftpDownloadDirPlan,
  SftpUploadDirPlan,
  SftpWriteOutcome,
} from './types';

/** 界面语言代码（同步给后端，供 AI 提示词与后端文案使用） */
export type AppLanguage =
  | 'en'
  | 'zh-CN'
  | 'zh-TW'
  | 'ja'
  | 'ko'
  | 'de'
  | 'fr'
  | 'it'
  | 'pt'
  | 'ru'
  | 'ar';

/** 切换后端语言：持久化到设置表，后续提示词与错误文案按该语言生成 */
export const setAppLanguage = (lang: AppLanguage) =>
  invoke<void>('set_app_language', { lang });
export const getAppLanguage = () => invoke<AppLanguage>('get_app_language');

/** 读取用户保存过的界面语言；从未选择过时返回 null（首次启动弹窗判定用） */
export const getSavedAppLanguage = () =>
  invoke<AppLanguage | null>('get_saved_app_language');

export const listHosts = () => invoke<Host[]>('list_hosts');
export const createHost = (input: HostInput) => invoke<Host>('create_host', { input });
export const updateHost = (host: Host) => invoke<void>('update_host', { host });
export const deleteHost = (id: string) => invoke<void>('delete_host', { id });
/** 导入 ~/.ssh/config；dryRun 为 true 时只解析统计（供导入前确认弹窗预览），不写库 */
export const importSshConfig = (dryRun = false) =>
  invoke<ImportResult>('import_ssh_config', { dryRun });
export const saveHostPassword = (id: string, password: string) =>
  invoke<void>('save_host_credentials', { id, password });
export const saveHostKeyPassphrase = (id: string, passphrase: string) =>
  invoke<void>('save_host_key_passphrase', { id, passphrase });
export const testHostConnection = (
  host: Host,
  password?: string,
  passphrase?: string,
) => invoke<TestResult>('test_host_connection', { host, password, passphrase });

export const listAiProviders = () => invoke<AiProvider[]>('list_ai_providers');
export const saveAiProvider = (input: AiProviderInput, id?: string) =>
  invoke<AiProvider>('save_ai_provider', { input, id });
export const deleteAiProvider = (id: string) =>
  invoke<void>('delete_ai_provider', { id });
export const setActiveAiModel = (providerId: string, modelId: string) =>
  invoke<void>('set_active_ai_model', { providerId, modelId });
export const setActiveAiProvider = (providerId: string) =>
  invoke<void>('set_active_ai_provider', { providerId });
export const getAiMaxToolRounds = () => invoke<number>('get_ai_max_tool_rounds');
export const saveAiMaxToolRounds = (value: number) =>
  invoke<number>('save_ai_max_tool_rounds', { value });
export const listAiRules = () => invoke<AiRule[]>('list_ai_rules');
export const addAiRule = (pattern: string) =>
  invoke<AiRule>('add_ai_rule', { pattern });
export const deleteAiRule = (id: string) =>
  invoke<void>('delete_ai_rule', { id });
export const listAuditLogs = (limit?: number) =>
  invoke<AuditLog[]>('list_audit_logs', { limit });
export const clearAuditLogs = () => invoke<number>('clear_audit_logs');
export const checkForUpdate = () => invoke<UpdateInfo>('check_for_update');
export const getAppVersion = () => invoke<string>('get_app_version');
/** 应用启动时调用一次：累计启动次数并判断是否应弹出 GitHub Star 引导 */
export const recordLaunch = () => invoke<LaunchState>('record_launch');
/** Star 引导「以后再说」：间隔若干次启动后再提示 */
export const starPromptSnooze = () => invoke<void>('star_prompt_snooze');
/** Star 引导「去 Star / 不再提示」：永久关闭 */
export const starPromptDismiss = () => invoke<void>('star_prompt_dismiss');

export interface SftpResult {
  ok: boolean;
  text: string;
}

export const sftpList = (hostId: string, path: string) =>
  invoke<SftpEntry[]>('sftp_list', { hostId, path });
export const sftpDownload = (
  hostId: string,
  remote: string,
  local: string,
  transferId: string,
) => invoke<SftpResult>('sftp_download', { hostId, remote, local, transferId });
export const sftpUpload = (
  hostId: string,
  local: string,
  remote: string,
  transferId: string,
  confirmed: boolean,
) => invoke<SftpResult>('sftp_upload', { hostId, local, remote, transferId, confirmed });
/** 目录上传预检：统计文件/目录数、总大小、跳过项，并检查远端同名目标 */
export const sftpUploadDirPlan = (hostId: string, local: string, remote: string) =>
  invoke<SftpUploadDirPlan>('sftp_upload_dir_plan', { hostId, local, remote });
/**
 * 上传整个本地目录。
 * `confirmed` 表示用户已确认敏感路径，`mergeConfirmed` 表示已确认合并覆盖已有目录。
 */
export const sftpUploadDir = (
  hostId: string,
  local: string,
  remote: string,
  transferId: string,
  confirmed: boolean,
  mergeConfirmed: boolean,
) =>
  invoke<SftpResult>('sftp_upload_dir', {
    hostId,
    local,
    remote,
    transferId,
    confirmed,
    mergeConfirmed,
  });
/** 目录下载预检：统计远端目录的文件/目录数与总大小，标记敏感目标与跳过项 */
export const sftpDownloadDirPlan = (hostId: string, remote: string) =>
  invoke<SftpDownloadDirPlan>('sftp_download_dir_plan', { hostId, remote });
/** 本地下载目标检查：返回 none / dir / file（同名目录需要合并确认） */
export const sftpLocalTargetState = (local: string, name: string) =>
  invoke<'none' | 'dir' | 'file'>('sftp_local_target_state', { local, name });
/**
 * 下载整个远端目录到所选本地目录（以远端目录名为子目录）。
 * `confirmed` 表示用户已确认目录内的敏感路径，
 * `mergeConfirmed` 表示已确认合并覆盖本地已存在的同名目录。
 */
export const sftpDownloadDir = (
  hostId: string,
  remote: string,
  local: string,
  transferId: string,
  confirmed: boolean,
  mergeConfirmed: boolean,
) =>
  invoke<SftpResult>('sftp_download_dir', {
    hostId,
    remote,
    local,
    transferId,
    confirmed,
    mergeConfirmed,
  });
export const sftpExists = (hostId: string, path: string) =>
  invoke<boolean>('sftp_exists', { hostId, path });
export const sftpCheckSensitive = (path: string) =>
  invoke<boolean>('sftp_check_sensitive', { path });
export const sftpCancelTransfer = (transferId: string) =>
  invoke<boolean>('sftp_cancel_transfer', { transferId });
export const sftpDelete = (hostId: string, path: string, confirmed: boolean) =>
  invoke<SftpResult>('sftp_delete', { hostId, path, confirmed });
export const sftpMkdir = (hostId: string, path: string) =>
  invoke<SftpResult>('sftp_mkdir', { hostId, path });
export const sftpRename = (
  hostId: string,
  from: string,
  to: string,
  confirmed: boolean,
) => invoke<SftpResult>('sftp_rename', { hostId, from, to, confirmed });
/** 读取远端文本文件（内置编辑器打开）；超限 / 二进制 / 非 UTF-8 会直接报错 */
export const sftpReadFile = (hostId: string, path: string) =>
  invoke<SftpFileContent>('sftp_read_file', { hostId, path });
/**
 * 保存远端文本文件。
 * `expectedMtime` 为打开时记录的 mtime，与远端当前值不一致时后端拒绝覆盖；
 * `confirmed` 为 true 表示敏感路径已由用户确认。
 */
export const sftpWriteFile = (
  hostId: string,
  path: string,
  content: string,
  expectedMtime: number | null,
  confirmed: boolean,
) =>
  invoke<SftpWriteOutcome>('sftp_write_file', {
    hostId,
    path,
    content,
    expectedMtime,
    confirmed,
  });

export const monitorSnapshot = (hostId: string) =>
  invoke<MonitorSnapshot>('monitor_snapshot', { hostId });
export const monitorHistory = (hostId: string, windowSecs = 1800) =>
  invoke<HostMetricPoint[]>('monitor_history', { hostId, windowSecs });
/** 主机监控实时状态（后台采集的最新快照 + 连接以来的历史点），面板打开时调用 */
export const monitorState = (hostId: string) =>
  invoke<MonitorState>('monitor_state', { hostId });
/** 一次性采集服务器静态信息（公网 IP / 国家 / 系统 / CPU / 内存），面板打开时调用 */
export const monitorHostInfo = (hostId: string) =>
  invoke<HostInfo>('monitor_host_info', { hostId });

export interface SftpProgressPayload {
  transfer_id: string;
  kind: 'upload' | 'download';
  transferred: number;
  total: number;
}

export const onSftpProgress = (cb: (payload: SftpProgressPayload) => void) =>
  listen<SftpProgressPayload>('sftp:progress', (event) => cb(event.payload));

export const startInspection = (hostId: string) =>
  invoke<string>('start_inspection', { hostId });
export const getInspectionReport = (id: string) =>
  invoke<InspectionReport | null>('get_inspection_report', { id });
export const listInspectionReports = (hostId?: string, limit?: number) =>
  invoke<InspectionReport[]>('list_inspection_reports', {
    hostId: hostId ?? null,
    limit: limit ?? 30,
  });
export const deleteInspectionReport = (id: string) =>
  invoke<void>('delete_inspection_report', { id });
export const getInspectionNotify = () =>
  invoke<boolean>('get_inspection_notify');
export const saveInspectionNotify = (enabled: boolean) =>
  invoke<void>('save_inspection_notify', { enabled });
export const getInspectionRequirements = (hostId: string) =>
  invoke<string>('get_inspection_requirements', { hostId });
export const saveInspectionRequirements = (
  hostId: string,
  requirements: string,
) =>
  invoke<void>('save_inspection_requirements', { hostId, requirements });
export const cancelInspection = (id: string) =>
  invoke<void>('cancel_inspection', { id });
export const onInspectionProgress = (
  cb: (payload: InspectionProgressPayload) => void,
) =>
  listen<InspectionProgressPayload>('inspection:progress', (event) =>
    cb(event.payload),
  );
export const onInspectionDone = (
  cb: (payload: InspectionDonePayload) => void,
) =>
  listen<InspectionDonePayload>('inspection:done', (event) =>
    cb(event.payload),
  );
export const onInspectionError = (
  cb: (payload: InspectionErrorPayload) => void,
) =>
  listen<InspectionErrorPayload>('inspection:error', (event) =>
    cb(event.payload),
  );

export const startRemediationPlanning = (reportId: string, intervention: string) =>
  invoke<string>('start_remediation_planning', { reportId, intervention });
export const getRemediation = (reportId: string) =>
  invoke<Remediation | null>('get_remediation', { reportId });
export const executeRemediation = (
  remediationId: string,
  steps: RemediationStepInput[],
) => invoke<void>('execute_remediation', { remediationId, steps });
export const cancelRemediation = (remediationId: string) =>
  invoke<void>('cancel_remediation', { remediationId });
export const retryRemediation = (remediationId: string) =>
  invoke<void>('retry_remediation', { remediationId });
export const onRemediationProgress = (
  cb: (payload: RemediationProgressPayload) => void,
) =>
  listen<RemediationProgressPayload>('remediation:progress', (event) =>
    cb(event.payload),
  );
export const onRemediationDone = (
  cb: (payload: RemediationDonePayload) => void,
) =>
  listen<RemediationDonePayload>('remediation:done', (event) =>
    cb(event.payload),
  );
export const onRemediationError = (
  cb: (payload: RemediationErrorPayload) => void,
) =>
  listen<RemediationErrorPayload>('remediation:error', (event) =>
    cb(event.payload),
  );

export const getAlertSettings = () =>
  invoke<AlertSettings>('get_alert_settings');
export const saveAlertSettings = (settings: AlertSettings) =>
  invoke<void>('save_alert_settings', { settings });
export const clearAlertPassword = () => invoke<void>('clear_alert_password');
export const clearWebhookSecret = () => invoke<void>('clear_webhook_secret');
export const getGuardSettings = () => invoke<GuardSettings>('get_guard_settings');
export const saveGuardSettings = (settings: GuardSettings) =>
  invoke<GuardSettings>('save_guard_settings', { settings });
export const guardStatus = () => invoke<GuardHostStatus[]>('guard_status');
export const installServerGuard = (hostId: string) =>
  invoke<string>('install_server_guard', { hostId });
export const uninstallServerGuard = (hostId: string) =>
  invoke<string>('uninstall_server_guard', { hostId });
export const serverGuardStatus = (hostId: string) =>
  invoke<string>('server_guard_status', { hostId });
export const syncServerGuard = (hostId: string) =>
  invoke<string>('sync_server_guard', { hostId });
export const testAlertSettings = (settings: AlertSettings) =>
  invoke<TestResult>('test_alert_settings', { settings });
export const getMcpService = () => invoke<McpService>('get_mcp_service');
export const saveMcpService = (input: McpServiceInput) =>
  invoke<McpService>('save_mcp_service', { input });
export const rotateMcpToken = () =>
  invoke<McpService>('rotate_mcp_token');
export const revealMcpToken = () => invoke<string>('reveal_mcp_token');
export const mcpApprove = (requestId: string, allow: boolean) =>
  invoke<void>('mcp_approve', { requestId, allow });
export const listMcpRules = () => invoke<McpRule[]>('list_mcp_rules');
export const addMcpRule = (pattern: string) =>
  invoke<McpRule>('add_mcp_rule', { pattern });
export const deleteMcpRule = (id: string) =>
  invoke<void>('delete_mcp_rule', { id });

export const getTerminalGuardSettings = () =>
  invoke<TerminalGuardSettings>('get_terminal_guard_settings');
export const saveTerminalGuardSettings = (settings: TerminalGuardSettings) =>
  invoke<TerminalGuardSettings>('save_terminal_guard_settings', { settings });
export const listTerminalRules = () =>
  invoke<TerminalRule[]>('list_terminal_rules');
export const addTerminalRule = (pattern: string) =>
  invoke<TerminalRule>('add_terminal_rule', { pattern });
export const deleteTerminalRule = (id: string) =>
  invoke<void>('delete_terminal_rule', { id });
export const resetTerminalRules = () =>
  invoke<TerminalRule[]>('reset_terminal_rules');
export const sessionGuardApprove = (
  sessionId: number,
  requestId: string,
  allow: boolean,
) => invoke<void>('session_guard_approve', { sessionId, requestId, allow });

export const onTerminalGuardApproval = (
  cb: (payload: TerminalGuardApproval) => void,
) =>
  listen<TerminalGuardApproval>('terminal:guard-approval', (event) =>
    cb(event.payload),
  );

export interface HostKeyConfirmPayload {
  key: string;
  host: string;
  port: string;
  fingerprint: string;
  key_type: string;
}

export const onHostKeyConfirm = (
  cb: (payload: HostKeyConfirmPayload) => void,
) =>
  listen<HostKeyConfirmPayload>('ssh:host-key-confirm', (event) =>
    cb(event.payload),
  );
export const sshConfirmHostKey = (key: string, trust: boolean) =>
  invoke<void>('ssh_confirm_host_key', { key, trust });
export const onMcpApprovalRequest = (
  cb: (payload: McpApprovalRequest) => void,
) => listen<McpApprovalRequest>('mcp:approval-request', (event) => cb(event.payload));
export const testAiProvider = (p: {
  base_url: string;
  model: string;
  api_key?: string;
  id?: string;
}) =>
  invoke<TestResult>('test_ai_provider', {
    baseUrl: p.base_url,
    model: p.model,
    apiKey: p.api_key,
    id: p.id,
  });

export const listRemoteAiModels = (p: {
  base_url: string;
  api_key?: string;
  id?: string;
}) =>
  invoke<RemoteAiModel[]>('list_remote_ai_models', {
    baseUrl: p.base_url,
    apiKey: p.api_key,
    id: p.id,
  });

export const agentChat = (
  sessionId: number,
  conversationId: string,
  message: string,
  permissionMode: 'all' | 'smart' | 'none',
  /** 随消息附带的图片（data URL），仅视觉模型可用 */
  images: string[] = [],
) =>
  invoke<void>('agent_chat', {
    sessionId,
    conversationId,
    message,
    permissionMode,
    images,
  });
export const agentApprove = (
  conversationId: string,
  toolCallId: string,
  allow: boolean,
) => invoke<void>('agent_approve', { conversationId, toolCallId, allow });
export const agentContinue = (conversationId: string, allow: boolean) =>
  invoke<void>('agent_continue', { conversationId, allow });
export const agentCancel = (conversationId: string) =>
  invoke<void>('agent_cancel', { conversationId });
export const listConversations = (hostId: string) =>
  invoke<ConversationSummary[]>('list_conversations', { hostId });
export const createConversation = (hostId: string) =>
  invoke<ConversationSummary>('create_conversation', { hostId });
export const deleteConversation = (hostId: string, conversationId: string) =>
  invoke<void>('delete_conversation', { hostId, conversationId });
export const getConversationState = (hostId: string, conversationId: string) =>
  invoke<ConversationState>('get_conversation_state', { hostId, conversationId });
export const getContextUsage = (
  hostId: string,
  conversationId: string,
  sessionId: number,
  contextWindow: number,
  model: string,
) =>
  invoke<ContextUsage>('get_context_usage', {
    hostId,
    conversationId,
    sessionId,
    contextWindow,
    model,
  });

export interface AiStreamPayload {
  session_id: number;
  conversation_id: string;
  /** 实时事件序号（快照去重用） */
  seq: number;
  delta: string;
}

export interface AiToolPayload {
  session_id: number;
  conversation_id: string;
  seq: number;
  tool_call_id: string;
  name: string;
  args: Record<string, unknown>;
  state: 'request' | 'denied' | 'running' | 'result' | 'error';
  output?: string | null;
  /** request/denied 态附带：审批原因 */
  reason?: string | null;
  /** request 态附带：审批超时秒数，超时按拒绝处理 */
  timeout_secs?: number | null;
}

export interface AiDonePayload {
  session_id: number;
  conversation_id: string;
}

export interface AiErrorPayload {
  session_id: number;
  conversation_id: string;
  message: string;
}

export interface AiPlanPayload {
  session_id: number;
  conversation_id: string;
  seq: number;
  plan: TaskPlan;
}

export interface AiRoundsExhaustedPayload {
  session_id: number;
  conversation_id: string;
  seq: number;
  /** 本批已完成的模型往返轮次 */
  rounds_done: number;
  /** 每次「继续」追加的轮次数 */
  batch: number;
  /** 等待继续确认的秒数，超时按停止处理 */
  timeout_secs: number;
}

export interface AiRoundsResolvedPayload {
  session_id: number;
  conversation_id: string;
  seq: number;
  continued: boolean;
  /** 是否因等待超时而自动停止 */
  timed_out: boolean;
}

export const onAiStream = (
  cb: (
    sessionId: number,
    conversationId: string,
    delta: string,
    seq: number,
  ) => void,
) =>
  listen<AiStreamPayload>('ai:stream', (event) =>
    cb(
      event.payload.session_id,
      event.payload.conversation_id,
      event.payload.delta,
      event.payload.seq,
    ),
  );

export const onAiTool = (cb: (payload: AiToolPayload) => void) =>
  listen<AiToolPayload>('ai:tool', (event) => cb(event.payload));

export const onAiDone = (
  cb: (sessionId: number, conversationId: string) => void,
) =>
  listen<AiDonePayload>('ai:done', (event) =>
    cb(event.payload.session_id, event.payload.conversation_id),
  );

export const onAiError = (
  cb: (sessionId: number, conversationId: string, message: string) => void,
) =>
  listen<AiErrorPayload>('ai:error', (event) =>
    cb(event.payload.session_id, event.payload.conversation_id, event.payload.message),
  );

export const onAiPlan = (cb: (payload: AiPlanPayload) => void) =>
  listen<AiPlanPayload>('ai:plan', (event) => cb(event.payload));

export const onAiRoundsExhausted = (
  cb: (payload: AiRoundsExhaustedPayload) => void,
) =>
  listen<AiRoundsExhaustedPayload>('ai:rounds-exhausted', (event) =>
    cb(event.payload),
  );

export const onAiRoundsResolved = (
  cb: (payload: AiRoundsResolvedPayload) => void,
) =>
  listen<AiRoundsResolvedPayload>('ai:rounds-resolved', (event) =>
    cb(event.payload),
  );

export const onAiContext = (cb: (payload: ContextUsage) => void) =>
  listen<ContextUsage>('ai:context', (event) => cb(event.payload));

export interface HostConnectionChangedPayload {
  host_id: string;
  deleted: boolean;
}

/** 主机连接信息变更/删除：后端已关闭该主机的会话与运行时缓存，前端同步清理标签。 */
export const onHostConnectionChanged = (
  cb: (payload: HostConnectionChangedPayload) => void,
) =>
  listen<HostConnectionChangedPayload>('host:connection-changed', (event) =>
    cb(event.payload),
  );

export const openSession = (
  hostId: string,
  cols: number,
  rows: number,
  onData: Channel<ArrayBuffer>,
) => invoke<number>('open_session', { hostId, cols, rows, onData });
export const closeSession = (id: number) => invoke<void>('close_session', { id });
export const sessionInput = (
  id: number,
  data: number[],
  passthrough = false,
  consoleLine?: string | null,
) =>
  invoke<void>('session_input', {
    id,
    data,
    passthrough,
    consoleLine: consoleLine ?? null,
  });
export const resizeSession = (id: number, cols: number, rows: number) =>
  invoke<void>('session_resize', { id, cols, rows });
/** 终端会话当前跟踪到的远端工作目录；未知（尚未探测/上下文已切换）时返回 null。
 *  consoleLine 为终端当前控制台行（含提示符），后端据此校正失败 cd 造成的偏差 */
export const sessionCwd = (id: number, consoleLine?: string | null) =>
  invoke<string | null>('session_cwd', {
    id,
    consoleLine: consoleLine ?? null,
  });

/** 终端状态帧（帧首字节 0x01 后的 JSON 负载） */
export interface TerminalStatusFrame {
  status: 'exited' | 'closed';
  reason: 'exit' | 'disconnected' | null;
  exit_code: number | null;
}

export type TerminalFrame =
  | { kind: 'data'; data: Uint8Array }
  | { kind: 'status'; status: TerminalStatusFrame };

/** 解析终端二进制帧：首字节 0x00 = 字节流，0x01 = 状态 JSON */
export const decodeTerminalFrame = (buf: ArrayBuffer): TerminalFrame => {
  const bytes = new Uint8Array(buf);
  if (bytes[0] === 0x01) {
    const status = JSON.parse(
      new TextDecoder().decode(bytes.subarray(1)),
    ) as TerminalStatusFrame;
    return { kind: 'status', status };
  }
  return { kind: 'data', data: bytes.subarray(1) };
};

export const clipboardReadText = (): Promise<string> => clipboardRead();
export const clipboardWriteText = (text: string): Promise<void> =>
  clipboardWrite(text);
