import { useEffect, useState } from 'react';
import { SUPPORTED_LANGS, useI18n, type Lang } from '../i18n';
import logoUrl from '../assets/buffterm-logo.png';
import { XIcon } from './Icons';

interface Props {
  /** 提供时作为设置内的语言选择器（可关闭）；缺省时用于首次启动（必须选择） */
  onClose?: () => void;
}

/** 语言选择弹窗：点选项只是选中（高亮），点底部确认按钮才生效；首次启动不可关闭 */
export default function LanguageChoiceModal({ onClose }: Props) {
  const { t, lang, setLang } = useI18n();
  const [selected, setSelected] = useState<Lang>(lang);

  useEffect(() => {
    if (!onClose) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  return (
    <div
      className="modal-overlay language-choice-overlay"
      onMouseDown={(e) => {
        if (onClose && e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="modal language-choice-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="language-choice-title"
      >
        <img className="language-choice-logo" src={logoUrl} alt="buffTerm" />
        {onClose && (
          <button
            className="icon-btn language-choice-close"
            onClick={onClose}
            aria-label={t('common.close')}
          >
            <XIcon />
          </button>
        )}
        <h2 id="language-choice-title">{t('lang.modalTitle')}</h2>
        <p>{t('lang.modalDesc')}</p>
        <div
          className="language-choice-grid"
          role="radiogroup"
          aria-labelledby="language-choice-title"
        >
          {SUPPORTED_LANGS.map(({ code, label }) => (
            <button
              key={code}
              type="button"
              role="radio"
              aria-checked={code === selected}
              className={`btn language-choice-option${code === selected ? ' active' : ''}`}
              lang={code}
              onClick={() => setSelected(code)}
            >
              {label}
            </button>
          ))}
        </div>
        <button
          type="button"
          className="btn primary language-choice-confirm"
          onClick={() => {
            setLang(selected);
            onClose?.();
          }}
        >
          {t('common.confirm')}
        </button>
      </div>
    </div>
  );
}
