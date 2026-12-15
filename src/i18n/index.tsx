import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';
import { getSavedAppLanguage, setAppLanguage, type AppLanguage } from '../api';
import { zh, type Dict } from './zh';
import { en } from './en';
import { zhTW } from './zh-tw';
import { ja } from './ja';
import { ko } from './ko';
import { de } from './de';
import { fr } from './fr';
import { it } from './it';
import { pt } from './pt';
import { ru } from './ru';
import { ar } from './ar';

/** 界面语言（与后端 AppLanguage 一致） */
export type Lang = AppLanguage;

/** 语言偏好本地存储键（首帧即生效，无需等待后端） */
export const LANG_STORAGE_KEY = 'buffterm-lang';

/** 支持的语言及原生名称（首启弹窗与语言选择器共用） */
export const SUPPORTED_LANGS: { code: Lang; label: string }[] = [
  { code: 'en', label: 'English' },
  { code: 'zh-CN', label: '简体中文' },
  { code: 'zh-TW', label: '繁體中文' },
  { code: 'ja', label: '日本語' },
  { code: 'ko', label: '한국어' },
  { code: 'de', label: 'Deutsch' },
  { code: 'fr', label: 'Français' },
  { code: 'it', label: 'Italiano' },
  { code: 'pt', label: 'Português' },
  { code: 'ru', label: 'Русский' },
  { code: 'ar', label: 'العربية' },
];

const SUPPORTED_CODES: Lang[] = SUPPORTED_LANGS.map((l) => l.code);

const SHORT_LABELS: Record<Lang, string> = {
  en: 'EN',
  'zh-CN': '简',
  'zh-TW': '繁',
  ja: '日',
  ko: '한',
  de: 'DE',
  fr: 'FR',
  it: 'IT',
  pt: 'PT',
  ru: 'RU',
  ar: 'ع',
};

const LOCALE_TAGS: Record<Lang, string> = {
  en: 'en-US',
  'zh-CN': 'zh-CN',
  'zh-TW': 'zh-TW',
  ja: 'ja-JP',
  ko: 'ko-KR',
  de: 'de-DE',
  fr: 'fr-FR',
  it: 'it-IT',
  pt: 'pt-BR',
  ru: 'ru-RU',
  ar: 'ar-AR',
};

/** 日期/数字格式化使用的 BCP-47 locale */
export function localeTag(lang: Lang): string {
  return LOCALE_TAGS[lang] ?? 'en-US';
}

/** 紧凑按钮上显示的语言短标记 */
export function langShortLabel(lang: Lang): string {
  return SHORT_LABELS[lang] ?? 'EN';
}

/** 把外部/旧版语言值规范化为支持的代码（兼容旧值 zh、大小写与下划线） */
export function normalizeLang(raw: string | null | undefined): Lang | null {
  if (!raw || typeof raw !== 'string') return null;
  const normalized = raw.trim().toLowerCase().replace(/_/g, '-');
  if (!normalized) return null;
  if (normalized === 'zh' || normalized === 'zh-cn' || normalized === 'zh-hans') return 'zh-CN';
  if (
    normalized === 'zh-tw' ||
    normalized === 'zh-hk' ||
    normalized === 'zh-mo' ||
    normalized === 'zh-hant' ||
    (normalized.startsWith('zh-') &&
      (normalized.includes('tw') || normalized.includes('hk') || normalized.includes('mo') || normalized.includes('hant')))
  ) {
    return 'zh-TW';
  }
  const base = normalized.split('-')[0];
  if (base === 'zh') return 'zh-CN';
  const match = SUPPORTED_CODES.find((code) => code.toLowerCase() === base);
  return match ?? null;
}

/** 翻译函数的键类型：字典中实际存在的键 */
export type DictKey = keyof Dict;

/** 文案插值参数：`{name}` 形式占位符 */
export type TParams = Record<string, string | number>;

export type TFunc = (key: DictKey, params?: TParams) => string;

const DICTS: Record<Lang, Dict> = {
  en,
  'zh-CN': zh,
  'zh-TW': zhTW,
  ja,
  ko,
  de,
  fr,
  it,
  pt,
  ru,
  ar,
};

/** 读取本地缓存的语言偏好；没有或非法时返回 null */
function getStoredLang(): Lang | null {
  try {
    return normalizeLang(localStorage.getItem(LANG_STORAGE_KEY));
  } catch {
    /* ignore storage errors */
  }
  return null;
}

/** 首帧预选语言：本地有缓存用缓存，否则按英文（最终是否首次启动由 Provider 以数据库为准判定） */
export function readSavedLang(): Lang {
  return getStoredLang() ?? 'en';
}

/** 把 `{key}` 占位符替换为参数值；未提供对应参数时原样保留 */
export function formatText(template: string, params?: TParams): string {
  return template.replace(/\{(\w+)\}/g, (raw, key: string) =>
    params && key in params ? String(params[key]) : raw,
  );
}

/** 按语言取词（供非 React 环境，如事件回调、工具函数使用）；缺失键回退英文 */
export function translate(lang: Lang, key: DictKey, params?: TParams): string {
  const dict = DICTS[lang] ?? DICTS.en;
  return formatText(dict[key] ?? DICTS.en[key] ?? key, params);
}

interface I18nValue {
  /** 当前界面语言 */
  lang: Lang;
  /** 首次启动且用户从未选择过语言时为 true，由 App 弹出语言选择弹窗 */
  needsLanguageChoice: boolean;
  /** 切换语言：更新本地存储、界面文案并同步到后端（AI 提示词与后端错误文案） */
  setLang: (lang: Lang) => void;
  /** 翻译函数 */
  t: TFunc;
}

const I18nContext = createContext<I18nValue>({
  lang: 'en',
  needsLanguageChoice: false,
  setLang: () => {},
  t: (key, params) => translate('en', key, params),
});

export function I18nProvider({ children }: { children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(readSavedLang);
  const [needsLanguageChoice, setNeedsLanguageChoice] = useState(false);

  // 同步 <html lang/dir>：屏幕阅读器据此选择发音，浏览器也据此选择字体与断行规则
  useEffect(() => {
    document.documentElement.lang = lang;
    document.documentElement.dir = lang === 'ar' ? 'rtl' : 'ltr';
  }, [lang]);

  // 以数据库为准判断语言是否已由用户选择：有值则沿用并刷新本地缓存；
  // 没有值说明是首次启动（忽略可能残留的本地缓存），界面先按英文显示并弹出语言选择，
  // 选择前不写入任何默认值。
  useEffect(() => {
    let cancelled = false;
    const localSaved = getStoredLang();
    getSavedAppLanguage()
      .then((raw) => {
        if (cancelled) return;
        const saved = normalizeLang(raw);
        if (saved) {
          setLangState(saved);
          try {
            localStorage.setItem(LANG_STORAGE_KEY, saved);
          } catch {
            /* ignore storage errors */
          }
          setAppLanguage(saved).catch(() => {});
        } else {
          setLangState('en');
          setNeedsLanguageChoice(true);
        }
      })
      .catch(() => {
        if (cancelled) return;
        if (localSaved) {
          setLangState(localSaved);
          setAppLanguage(localSaved).catch(() => {});
        } else {
          setLangState('en');
          setNeedsLanguageChoice(true);
        }
      });
    return () => {
      cancelled = true;
    };
    // 仅首次挂载判定；后续切换在 setLang 中同步
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const setLang = useCallback((next: Lang) => {
    setLangState(next);
    setNeedsLanguageChoice(false);
    try {
      localStorage.setItem(LANG_STORAGE_KEY, next);
    } catch {
      /* ignore storage errors */
    }
    setAppLanguage(next).catch(() => {});
  }, []);

  const value = useMemo<I18nValue>(
    () => ({
      lang,
      needsLanguageChoice,
      setLang,
      t: (key, params) => translate(lang, key, params),
    }),
    [lang, needsLanguageChoice, setLang],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

/** 完整 i18n 上下文（语言 + 切换 + 翻译） */
export function useI18n(): I18nValue {
  return useContext(I18nContext);
}

/** 只要翻译函数时使用，避免订阅 lang 之外的字段 */
export function useT(): TFunc {
  return useContext(I18nContext).t;
}

export type { Dict };
export { zh, en };
