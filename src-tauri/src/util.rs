//! 通用工具函数：时间戳、字符串截断、shell 转义、错误提取、命令输出格式化、随机 token。

use crate::russh::ExecResult;
use std::path::PathBuf;

/// 当前 Unix 时间戳（秒）。
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 当前 Unix 时间戳（毫秒）：对话列表排序/展示用，避免同一秒内多条记录无法区分。
pub fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 短字段截断（审计摘要、巡检摘要等），超长用省略号结尾。
pub fn truncate(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let head: String = chars[..max].iter().collect();
        format!("{head}…")
    }
}

/// 命令 / 基线输出截断，带换行提示，用于回填给模型或展示的长文本。
/// 头尾各保留一半：命令回显、报错、汇总结论通常在尾部，只留头部会丢关键信息。
pub fn truncate_output(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let head_len = max / 2;
        let tail_len = max.saturating_sub(head_len);
        let head: String = chars[..head_len].iter().collect();
        let tail: String = chars[chars.len() - tail_len..].iter().collect();
        let omitted = chars.len().saturating_sub(max);
        format!(
            "{head}\n...[{}{omitted}{}]...\n{tail}",
            crate::i18n::t("输出过长，已省略 ", "output too long, omitted "),
            crate::i18n::t(" 字符", " characters")
        )
    }
}

/// 单引号安全转义，用于把用户/模型提供的路径拼接进 shell 命令（' → '\''）。
pub fn shq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// 从 AI 平台的非成功响应里提取可读错误信息。
pub fn extract_error(text: &str, status: reqwest::StatusCode) -> String {
    let detail = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(String::from))
        .unwrap_or_else(|| text.chars().take(200).collect());
    format!(
        "{} HTTP {}: {}",
        crate::i18n::t("AI 平台返回", "The AI platform returned"),
        status.as_u16(),
        detail
    )
}

/// 格式化命令输出的正文部分：stderr 为空时用按到达顺序合并的 text（现有行为）；
/// stderr 有内容时分开标注 stdout / stderr 两段。
fn exec_output_body(out: &ExecResult) -> String {
    if out.stderr.trim().is_empty() {
        out.text.trim().to_string()
    } else if out.stdout.trim().is_empty() {
        format!("[stderr]\n{}", out.stderr.trim())
    } else {
        format!("{}\n[stderr]\n{}", out.stdout.trim(), out.stderr.trim())
    }
}

/// 超时 / 非零退出码标记，追加在正文之后。
fn exec_output_markers(out: &ExecResult) -> String {
    let mut text = String::new();
    if out.timed_out {
        text.push_str(crate::i18n::t(
            "\n[命令执行超时，输出可能不完整]",
            "\n[command timed out; output may be incomplete]",
        ));
    }
    if let Some(code) = out.exit_code {
        if code != 0 {
            text.push_str(&format!(
                "\n[{}{code}]",
                crate::i18n::t("退出码 ", "exit code ")
            ));
        }
    }
    text
}

/// 统一格式化命令输出：正文 trim + 超长截断（头 8000 + 尾 4000）+ 超时/退出码标记。
pub fn format_exec_output(out: &ExecResult) -> String {
    let mut text = exec_output_body(out);
    const MAX: usize = 12000;
    if text.chars().count() > MAX {
        let head: String = text.chars().take(8000).collect();
        let tail: String = text.chars().skip(text.chars().count() - 4000).collect();
        text = format!(
            "{head}\n...[{}]...\n{tail}",
            crate::i18n::t("输出过长，已截断", "output too long, truncated")
        );
    }
    text.push_str(&exec_output_markers(out));
    text
}

/// 与 format_exec_output 相同的排版但不截断正文：供 Agent 归档完整捕获后
/// 再自行生成有界预览。注意输出本身仍受 SSH 层 8MB 累积上限约束，
/// 超出上限的部分在采集时已被丢弃、无法经此恢复。
pub fn format_exec_output_full(out: &ExecResult) -> String {
    format!("{}{}", exec_output_body(out), exec_output_markers(out))
}

/// 生成随机 token（两个 UUID 拼成 64 位 hex）。
pub fn generate_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn home_dir_from(
    home: Option<&str>,
    userprofile: Option<&str>,
    homedrive: Option<&str>,
    homepath: Option<&str>,
) -> Option<PathBuf> {
    if let Some(home) = home.filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(home));
    }
    if let Some(profile) = userprofile.filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(profile));
    }
    match (homedrive, homepath) {
        (Some(drive), Some(path)) if !drive.is_empty() && !path.is_empty() => {
            Some(PathBuf::from(format!("{drive}{path}")))
        }
        _ => None,
    }
}

pub fn user_home_dir() -> Option<PathBuf> {
    home_dir_from(
        std::env::var("HOME").ok().as_deref(),
        std::env::var("USERPROFILE").ok().as_deref(),
        std::env::var("HOMEDRIVE").ok().as_deref(),
        std::env::var("HOMEPATH").ok().as_deref(),
    )
}

fn username_from(user: Option<&str>, username: Option<&str>) -> String {
    user.into_iter()
        .chain(username)
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// 本机用户名（Unix 用 USER，Windows 用 USERNAME）。
/// ssh 在配置里没有 `User` 时就是用本机用户名登录远端，
/// 导入 ~/.ssh/config 时按同一语义回填，避免导入出用户名为空的主机。
pub fn local_username() -> String {
    username_from(
        std::env::var("USER").ok().as_deref(),
        std::env::var("USERNAME").ok().as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_output_keeps_head_and_tail() {
        let head = "HEAD".repeat(10);
        let tail = "TAIL".repeat(10);
        let input = format!("{head}{}{tail}", "x".repeat(200));
        let out = truncate_output(&input, 80);
        assert!(out.starts_with("HEAD"), "应保留头部: {out}");
        assert!(out.ends_with("TAIL"), "应保留尾部: {out}");
        assert!(out.contains("已省略"), "应提示省略字符数: {out}");
    }

    #[test]
    fn truncate_output_noop_when_short() {
        assert_eq!(truncate_output("short", 80), "short");
    }

    fn exec(text: &str, stderr: &str) -> ExecResult {
        ExecResult {
            text: text.to_string(),
            stdout: text.to_string(),
            stderr: stderr.to_string(),
            exit_code: Some(0),
            timed_out: false,
        }
    }

    /// 传统行为保持：正文超 12000 字符按「头 8000 + 尾 4000」截断并带截断标记；
    /// stderr 有内容时拆分 stdout/stderr 两段；超时/退出码标记追加在尾部。
    #[test]
    fn format_exec_output_keeps_legacy_bounds() {
        let out = exec(&"A".repeat(20_000), "");
        let text = format_exec_output(&out);
        assert!(
            text.chars().count() < 13_000,
            "截断后应约 12000+标记: {}",
            text.chars().count()
        );
        assert!(
            text.contains("已截断") || text.contains("truncated"),
            "{text}"
        );
        assert!(text.starts_with("AAAA"));
        // 头 8000 + 尾 4000
        assert!(text.chars().take(8_000).all(|c| c == 'A'));
        let with_err = exec("ok", "warn");
        let text = format_exec_output(&with_err);
        assert!(text.contains("[stderr]") && text.contains("warn"), "{text}");
        let mut timed = exec("ok", "");
        timed.timed_out = true;
        timed.exit_code = Some(137);
        let text = format_exec_output(&timed);
        assert!(
            text.contains("超时") || text.contains("timed out"),
            "{text}"
        );
        assert!(text.contains("137"), "{text}");
    }

    /// 完整版排版与截断版相同（stderr 拆分、超时/退出码标记），但正文一刀不截。
    #[test]
    fn format_exec_output_full_never_truncates_body() {
        let body = format!(
            "{}\nMIDDLE-MARK\n{}",
            "H".repeat(10_000),
            "T".repeat(10_000)
        );
        let out = exec(&body, "");
        let text = format_exec_output_full(&out);
        assert_eq!(text.trim(), body, "完整版必须逐字保留正文");
        assert!(!text.contains("已截断"), "完整版不应有截断标记");
        let with_err = exec(&body, "warn");
        let text = format_exec_output_full(&with_err);
        assert!(
            text.contains("[stderr]") && text.contains("MIDDLE-MARK"),
            "{text}"
        );
        let mut timed = exec("ok", "");
        timed.timed_out = true;
        let text = format_exec_output_full(&timed);
        assert!(
            text.contains("超时") || text.contains("timed out"),
            "{text}"
        );
    }

    #[test]
    fn home_dir_prefers_home_then_windows_fallbacks() {
        assert_eq!(
            home_dir_from(Some("/home/u"), Some("C:\\U"), Some("C:"), Some("\\U")),
            Some(PathBuf::from("/home/u"))
        );
        assert_eq!(
            home_dir_from(None, Some("C:\\U"), Some("C:"), Some("\\D")),
            Some(PathBuf::from("C:\\U"))
        );
        assert_eq!(
            home_dir_from(Some(""), None, Some("C:"), Some("\\U")),
            Some(PathBuf::from("C:\\U"))
        );
        assert_eq!(home_dir_from(None, None, None, None), None);
        assert_eq!(home_dir_from(None, None, Some("C:"), None), None);
    }

    #[test]
    fn username_prefers_unix_var_then_windows_var() {
        assert_eq!(username_from(Some("alice"), Some("bob")), "alice");
        assert_eq!(username_from(None, Some("bob")), "bob");
        assert_eq!(username_from(Some(""), Some("bob")), "bob");
        assert_eq!(username_from(Some("  "), Some("bob")), "bob");
        assert_eq!(username_from(Some(" alice "), None), "alice");
        assert_eq!(username_from(None, None), "");
    }
}
