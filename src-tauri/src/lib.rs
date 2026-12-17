mod alert;
mod ai;
mod agent;
mod audit;
mod credentials;
mod cwd;
mod db;
mod guard;
mod hosts;
mod i18n;
mod i18n_catalog;
mod inspection;
mod mcp;
mod models;
mod monitor;
mod remediation;
mod russh;
mod safety;
mod session;
mod sftp;
mod sshconfig;
mod tray;
mod update;
mod util;
mod watch;

use std::sync::Arc;
use db::Db;
use agent::AgentManager;
use russh::RusshManager;
use session::SessionManager;
use std::io;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // 单实例：第二个进程直接退出并聚焦已存在的窗口。否则两个实例会同时
        // 打开同一个 SQLite、争用 MCP 端口并互相覆盖 settings。
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        // 文件日志：Windows release 没有控制台，只有 eprintln 会丢失现场。
        .plugin(
            tauri_plugin_log::Builder::new()
                .target(tauri_plugin_log::Target::new(
                    tauri_plugin_log::TargetKind::LogDir {
                        file_name: Some("buffterm".into()),
                    },
                ))
                .target(tauri_plugin_log::Target::new(
                    tauri_plugin_log::TargetKind::Stdout,
                ))
                .level(log::LevelFilter::Info)
                .build(),
        )
        .setup(|app| {
            let dir = app
                .path()
                .app_data_dir()
                .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
            std::fs::create_dir_all(&dir).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::Other,
                    format!(
                        "{}: {e}",
                        crate::i18n::t("无法创建数据目录", "Failed to create the data directory")
                    ),
                )
            })?;
            let db = Db::open(&dir.join("buffterm.db")).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::Other,
                    format!(
                        "{}: {e}",
                        crate::i18n::t("打开数据库失败", "Failed to open the database")
                    ),
                )
            })?;
            let db = std::sync::Arc::new(db);
            crate::db::init_global(db.clone());
            // 载入已保存的界面语言：决定后续 AI 提示词与后端错误文案
            crate::i18n::init(&db);
            crate::russh::init_app_handle(app.handle());
            crate::russh::spawn_idle_reaper(app.handle().clone());
            // 迁移旧版本的明文敏感凭据（MCP token / SMTP 密码）到加密存储
            crate::credentials::migrate_plaintext_secrets();
            // 清理 90 天前的历史指标数据，控制 SQLite 体积
            let cutoff = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
                .saturating_sub(90 * 24 * 3600);
            let _ = db.prune_metrics(cutoff);
            // 清理 365 天前的审计日志
            let audit_cutoff = cutoff.saturating_sub(275 * 24 * 3600);
            let _ = db.prune_audit_logs(audit_cutoff);
            // 清理从未发过消息的空对话残留行
            let _ = db.prune_empty_ai_conversations();
            // 上次异常退出遗留的「运行中」巡检/整改标记为已取消
            let _ = db.mark_stale_running_cancelled();
            // 回收上次运行（含崩溃/强杀）残留的 agent 输出归档目录：
            // 仍被进程持有的目录经 .live 文件锁跳过，后台线程不拖慢启动
            let _ = std::thread::Builder::new()
                .name("archive-sweep".into())
                .spawn(crate::agent::archive_startup_sweep);
            app.manage(db);
            app.manage(inspection::InspectionManager::default());
            app.manage(remediation::RemediationManager::default());
            app.manage(mcp::McpServiceManager::default());
            app.manage(mcp::ApprovalRegistry::default());
            app.manage(mcp::McpCancelRegistry::default());
            app.manage(sftp::SftpTransferRegistry::default());
            app.manage(sftp::SftpSessionManager::default());
            app.manage(watch::GuardManager::default());
            // 托盘先建好：客户端值守启用时关闭主窗口会隐藏到这里，而不是退出进程
            tray::init(app.handle());
            // 恢复客户端值守：按持久化配置重建每台主机的实时守护任务
            watch::start_from_settings(app.handle());
            // 若上次退出前开启了 MCP 服务，启动时自动恢复
            let mcp_enabled = app
                .state::<Arc<Db>>()
                .get_mcp_service()
                .map(|c| c.enabled)
                .unwrap_or(false);
            if mcp_enabled {
                match mcp::start_service(app.handle(), &app.state::<mcp::McpServiceManager>()) {
                    Ok(port) => {
                        // 默认端口被占时可能绑定随机端口，把实际端口写回数据库，
                        // 否则外部 MCP 客户端按旧端口连接会失败
                        match app.state::<Arc<Db>>().get_mcp_service() {
                            Ok(mut config) => {
                                if config.port != Some(port) {
                                    config.port = Some(port);
                                    let _ = app.state::<Arc<Db>>().save_mcp_service(&config);
                                }
                            }
                            Err(e) => log::error!(
                                "[mcp] {}: {e}",
                                crate::i18n::t("读取 MCP 配置失败", "Failed to read MCP config")
                            ),
                        }
                    }
                    Err(e) => log::error!(
                        "[mcp] {}: {e}",
                        crate::i18n::t("启动 MCP 服务失败", "Failed to start MCP service")
                    ),
                }
            }
            Ok(())
        })
        .manage(SessionManager::default())
        .manage(RusshManager::new())
        .manage(monitor::MonitorManager::default())
        .manage(AgentManager::default())
        .on_window_event(|window, event| {
            // 客户端值守启用时把「关闭」改成「隐藏到托盘」，否则值守会随窗口一起结束。
            // 未启用值守时不拦截，保持原有的关窗即退出行为。
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" && watch::is_active() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            i18n::get_app_language,
            i18n::get_saved_app_language,
            i18n::set_app_language,
            ai::list_ai_providers,
            ai::save_ai_provider,
            ai::delete_ai_provider,
            ai::get_ai_max_tool_rounds,
            ai::save_ai_max_tool_rounds,
            ai::set_active_ai_model,
            ai::set_active_ai_provider,
            ai::list_ai_rules,
            ai::add_ai_rule,
            ai::delete_ai_rule,
            ai::test_ai_provider,
            ai::list_remote_ai_models,
            agent::agent_chat,
            agent::agent_approve,
            agent::agent_continue,
            agent::agent_cancel,
            agent::list_conversations,
            agent::create_conversation,
            agent::delete_conversation,
            agent::get_conversation_state,
            agent::get_context_usage,
            audit::list_audit_logs,
            audit::clear_audit_logs,
            sftp::sftp_list,
            sftp::sftp_download,
            sftp::sftp_upload,
            sftp::sftp_upload_dir_plan,
            sftp::sftp_upload_dir,
            sftp::sftp_download_dir_plan,
            sftp::sftp_download_dir,
            sftp::sftp_local_target_state,
            sftp::sftp_delete,
            sftp::sftp_mkdir,
            sftp::sftp_rename,
            sftp::sftp_exists,
            sftp::sftp_check_sensitive,
            sftp::sftp_cancel_transfer,
            sftp::sftp_read_file,
            sftp::sftp_write_file,
            monitor::monitor_snapshot,
            monitor::monitor_history,
            monitor::monitor_state,
            monitor::monitor_host_info,
            inspection::start_inspection,
            inspection::get_inspection_report,
            inspection::list_inspection_reports,
            inspection::get_inspection_notify,
            inspection::save_inspection_notify,
            inspection::get_inspection_requirements,
            inspection::save_inspection_requirements,
            inspection::delete_inspection_report,
            inspection::cancel_inspection,
            watch::get_guard_settings,
            watch::save_guard_settings,
            watch::guard_status,
            watch::install_server_guard,
            watch::uninstall_server_guard,
            watch::server_guard_status,
            watch::sync_server_guard,
            remediation::start_remediation_planning,
            remediation::get_remediation,
            remediation::execute_remediation,
            remediation::cancel_remediation,
            remediation::retry_remediation,
            alert::get_alert_settings,
            alert::save_alert_settings,
            alert::clear_alert_password,
            alert::clear_webhook_secret,
            alert::test_alert_settings,
            mcp::get_mcp_service,
            mcp::save_mcp_service,
            mcp::rotate_mcp_token,
            mcp::reveal_mcp_token,
            mcp::mcp_approve,
            mcp::list_mcp_rules,
            mcp::add_mcp_rule,
            mcp::delete_mcp_rule,
            hosts::list_hosts,
            hosts::create_host,
            hosts::update_host,
            hosts::delete_host,
            hosts::import_ssh_config,
            hosts::save_host_credentials,
            hosts::save_host_key_passphrase,
            hosts::test_host_connection,
            session::open_session,
            session::close_session,
            session::session_input,
            session::session_resize,
            session::session_cwd,
            guard::get_terminal_guard_settings,
            guard::save_terminal_guard_settings,
            guard::list_terminal_rules,
            guard::add_terminal_rule,
            guard::delete_terminal_rule,
            guard::reset_terminal_rules,
            guard::session_guard_approve,
            russh::ssh_confirm_host_key,
            update::check_for_update,
            update::get_app_version,
            update::record_launch,
            update::star_prompt_snooze,
            update::star_prompt_dismiss
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // 退出时关闭 MCP 服务（停止监听端口），SSH 连接随进程退出自然释放；
            // agent 归档目录同步清理——Tauri 退出最终 process::exit，Drop 不可靠
            if let tauri::RunEvent::Exit = event {
                let manager = app.state::<mcp::McpServiceManager>();
                mcp::stop_service(&manager);
                app.state::<AgentManager>().cleanup_archives();
            }
        });
}
