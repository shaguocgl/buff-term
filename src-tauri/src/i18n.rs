//! 后端国际化（i18n）。
//!
//! 界面语言由前端通过 `set_app_language` 同步，持久化在 settings 表（键 `app_language`）。
//! 支持 11 种语言代码：zh-CN / zh-TW / en / ja / ko / de / fr / it / pt / ru / ar。
//! `t(zh, en)` 短文案：中文语言返回中文，英文返回英文，其余 9 种语言查编译期翻译目录
//! `i18n_catalog.rs`，缺失时 zh-TW 回退中文、其余回退英文；多行长文案（AI 提示词、报告、
//! 邮件等）仍按中文 / 英文两套书写，`is_en()` 对非中文语言返回 true。
//!
//! 默认语言为简体中文：既保持既有行为，也让 `cargo test` 中的中文断言（未显式切换语言时）继续成立。

use crate::db::Db;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use tauri::State;

/// 界面语言
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    /// 简体中文
    ZhCn,
    /// English
    En,
    /// 繁體中文
    ZhTw,
    /// 日本語
    Ja,
    /// 한국어
    Ko,
    /// Deutsch
    De,
    /// Français
    Fr,
    /// Italiano
    It,
    /// Português
    Pt,
    /// Русский
    Ru,
    /// العربية
    Ar,
}

const LANGS: [Lang; 11] = [
    Lang::ZhCn,
    Lang::En,
    Lang::ZhTw,
    Lang::Ja,
    Lang::Ko,
    Lang::De,
    Lang::Fr,
    Lang::It,
    Lang::Pt,
    Lang::Ru,
    Lang::Ar,
];

impl Lang {
    /// 在 9 个附加语言翻译目录中的列下标（简体中文 / 英文无）。
    pub fn extra_index(self) -> Option<usize> {
        match self {
            Lang::ZhTw => Some(0),
            Lang::Ja => Some(1),
            Lang::Ko => Some(2),
            Lang::De => Some(3),
            Lang::Fr => Some(4),
            Lang::It => Some(5),
            Lang::Pt => Some(6),
            Lang::Ru => Some(7),
            Lang::Ar => Some(8),
            _ => None,
        }
    }
}

/// 当前语言（`LANGS` 下标）。用原子变量保存，读取无需加锁。
static CURRENT: AtomicU8 = AtomicU8::new(0);

/// 当前语言
pub fn lang() -> Lang {
    LANGS
        .get(CURRENT.load(Ordering::Relaxed) as usize)
        .copied()
        .unwrap_or(Lang::ZhCn)
}

/// 是否走英文长文案分支：简体 / 繁体中文走中文，其余语言走英文。
pub fn is_en() -> bool {
    !matches!(lang(), Lang::ZhCn | Lang::ZhTw)
}

/// 切换当前语言（仅改内存状态，持久化见 `set_app_language`）
pub fn set_lang(next: Lang) {
    let index = LANGS.iter().position(|l| *l == next).unwrap_or(0) as u8;
    CURRENT.store(index, Ordering::Relaxed);
}

/// 解析语言标识：支持完整代码、地区子标签（如 zh-TW / pt-BR）、下划线写法与旧值 zh；
/// 未识别时回退简体中文。
pub fn parse_lang(value: &str) -> Lang {
    let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
    match normalized.as_str() {
        "zh" | "zh-cn" | "zh-hans" => return Lang::ZhCn,
        "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant" => return Lang::ZhTw,
        _ => {}
    }
    let base = normalized.split('-').next().unwrap_or("");
    match base {
        "zh" => {
            if normalized.contains("hant")
                || normalized.contains("tw")
                || normalized.contains("hk")
                || normalized.contains("mo")
            {
                Lang::ZhTw
            } else {
                Lang::ZhCn
            }
        }
        "en" => Lang::En,
        "ja" => Lang::Ja,
        "ko" => Lang::Ko,
        "de" => Lang::De,
        "fr" => Lang::Fr,
        "it" => Lang::It,
        "pt" => Lang::Pt,
        "ru" => Lang::Ru,
        "ar" => Lang::Ar,
        _ => Lang::ZhCn,
    }
}

/// 语言标识（与前端 `Lang` 一致）
pub fn as_str(value: Lang) -> &'static str {
    match value {
        Lang::ZhCn => "zh-CN",
        Lang::En => "en",
        Lang::ZhTw => "zh-TW",
        Lang::Ja => "ja",
        Lang::Ko => "ko",
        Lang::De => "de",
        Lang::Fr => "fr",
        Lang::It => "it",
        Lang::Pt => "pt",
        Lang::Ru => "ru",
        Lang::Ar => "ar",
    }
}

/// 按当前语言二选一（中 / 英）；其余语言查编译期目录，缺失回退英文
pub fn t(zh: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::ZhCn => zh,
        Lang::En => en,
        other => crate::i18n_catalog::lookup(other, en)
            .unwrap_or(if other == Lang::ZhTw { zh } else { en }),
    }
}

/// ip-api 支持的语言参数（远端 GEO_LANG 与本地兜底共用）；不支持的语言回退英文。
/// 支持列表：en / de / es / fr / ja / pt-BR / ru / zh-CN。
pub fn geo_api_lang() -> &'static str {
    match lang() {
        Lang::ZhCn | Lang::ZhTw => "zh-CN",
        Lang::Ja => "ja",
        Lang::De => "de",
        Lang::Fr => "fr",
        Lang::Pt => "pt-BR",
        Lang::Ru => "ru",
        _ => "en",
    }
}

/// 当前语言的名称（用于 AI 提示词中的输出语言约束）
pub fn reply_language_label() -> &'static str {
    match lang() {
        Lang::ZhCn => "简体中文",
        Lang::ZhTw => "繁體中文",
        Lang::En => "English",
        Lang::Ja => "Japanese (日本語)",
        Lang::Ko => "Korean (한국어)",
        Lang::De => "German (Deutsch)",
        Lang::Fr => "French (Français)",
        Lang::It => "Italian (Italiano)",
        Lang::Pt => "Portuguese (Português)",
        Lang::Ru => "Russian (Русский)",
        Lang::Ar => "Arabic (العربية)",
    }
}

/// 应用启动时载入已保存的语言（键不存在 / 损坏时保持默认中文）
pub fn init(db: &Db) {
    if let Ok(Some(saved)) = db.get_setting("app_language") {
        set_lang(parse_lang(&saved));
    }
}

/// 读取当前界面语言
#[tauri::command]
pub fn get_app_language() -> String {
    as_str(lang()).to_string()
}

/// 读取用户保存过的界面语言；从未选择过时返回 `None`（首次启动弹窗判定用）
#[tauri::command]
pub fn get_saved_app_language(db: State<'_, Arc<Db>>) -> Result<Option<String>, String> {
    db.get_setting("app_language").map_err(|e| e.to_string())
}

/// 切换界面语言并持久化：后续 AI 提示词、工具描述与错误文案都按新语言生成
#[tauri::command]
pub fn set_app_language(
    app: tauri::AppHandle,
    db: State<'_, Arc<Db>>,
    lang: String,
) -> Result<(), String> {
    let next = parse_lang(&lang);
    set_lang(next);
    db.set_setting("app_language", as_str(next))
        .map_err(|e| format!("{}: {e}", t("保存语言设置失败", "Failed to save language setting")))?;
    // 托盘菜单不在前端字典覆盖范围内，切换语言后同步重建
    crate::tray::refresh(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(parse_lang("en"), Lang::En);
        assert_eq!(parse_lang("EN"), Lang::En);
        assert_eq!(parse_lang("zh"), Lang::ZhCn);
        assert_eq!(parse_lang("zh-CN"), Lang::ZhCn);
        assert_eq!(parse_lang("zh_TW"), Lang::ZhTw);
        assert_eq!(parse_lang("zh-Hant-HK"), Lang::ZhTw);
        assert_eq!(parse_lang("ja-JP"), Lang::Ja);
        assert_eq!(parse_lang("ko"), Lang::Ko);
        assert_eq!(parse_lang("de"), Lang::De);
        assert_eq!(parse_lang("fr"), Lang::Fr);
        assert_eq!(parse_lang("it"), Lang::It);
        assert_eq!(parse_lang("pt-BR"), Lang::Pt);
        assert_eq!(parse_lang("ru"), Lang::Ru);
        assert_eq!(parse_lang("ar"), Lang::Ar);
        assert_eq!(parse_lang(""), Lang::ZhCn);
        assert_eq!(parse_lang("xx"), Lang::ZhCn);
    }

    #[test]
    fn language_codes_round_trip() {
        for lang in LANGS {
            assert_eq!(parse_lang(as_str(lang)), lang);
        }
        assert_eq!(as_str(Lang::ZhCn), "zh-CN");
        assert_eq!(as_str(Lang::En), "en");
    }

    #[test]
    fn t_picks_text_for_current_language() {
        // 默认语言为简体中文；此处不切换全局状态，避免与并行运行的其它测试互相干扰
        assert_eq!(lang(), Lang::ZhCn);
        assert_eq!(t("中文", "English"), "中文");
    }

    #[test]
    fn geo_api_lang_uses_ip_api_codes() {
        assert_eq!(geo_api_lang(), "zh-CN");
    }
}
