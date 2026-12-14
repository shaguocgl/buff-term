import { useCallback, useEffect, useRef, useState } from 'react';
import { sftpList } from '../api';
import { useT } from '../i18n';
import type { SftpEntry } from '../types';
import { fmtError } from '../utils/errors';
import { formatBytes, formatMtime, joinPath, parentPath } from '../utils/remote';
import { CheckIcon, FileIcon, FolderIcon, RefreshIcon } from './Icons';
import Modal from './Modal';

interface Props {
  hostId: string;
  /** file = 多选文件下载；dir = 选择当前打开的文件夹下载 */
  mode: 'file' | 'dir';
  /** 打开时的初始目录（通常是文件面板当前选中目录） */
  startPath: string;
  onPickFiles: (paths: string[]) => void;
  onPickDir: (path: string) => void;
  onClose: () => void;
}

/** 远端下载选择弹窗：只读浏览远端目录，选择文件（可多选）或当前文件夹后下载 */
export default function SftpDownloadPicker({
  hostId,
  mode,
  startPath,
  onPickFiles,
  onPickDir,
  onClose,
}: Props) {
  const t = useT();
  const [cwd, setCwd] = useState(startPath);
  const [entries, setEntries] = useState<SftpEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [pathInput, setPathInput] = useState(startPath);
  // 跨目录保留选择：切换目录时已勾选的文件不丢失
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  // 目录请求序号：快速切换目录时丢弃过期响应，避免旧目录覆盖新目录
  const loadSeqRef = useRef(0);

  const load = useCallback(
    async (path: string) => {
      const seq = ++loadSeqRef.current;
      setLoading(true);
      setError(null);
      try {
        const list = await sftpList(hostId, path);
        if (seq !== loadSeqRef.current) return;
        setEntries(list);
        setCwd(path);
        setPathInput(path);
      } catch (e) {
        if (seq !== loadSeqRef.current) return;
        setError(fmtError(e));
      } finally {
        if (seq === loadSeqRef.current) setLoading(false);
      }
    },
    [hostId],
  );

  // 只在挂载时加载初始目录：打开期间文件面板 cwd 变化不应打断弹窗内浏览
  const initialPathRef = useRef(startPath);
  useEffect(() => {
    void load(initialPathRef.current);
  }, [load]);

  const enterDir = (name: string) => void load(joinPath(cwd, name));

  const toggleFile = (full: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(full)) next.delete(full);
      else next.add(full);
      return next;
    });
  };

  const confirm = () => {
    if (mode === 'dir') onPickDir(cwd);
    else if (selected.size > 0) onPickFiles([...selected]);
    onClose();
  };

  const confirmDisabled = mode === 'file' && selected.size === 0;

  return (
    <Modal
      title={mode === 'file' ? t('sftp.downloadFileTitle') : t('sftp.downloadFolderTitle')}
      subtitle={cwd}
      onClose={onClose}
      className="modal-filepicker"
    >
      <div className="filepicker-bar">
        <input
          className="filepicker-path"
          value={pathInput}
          title={cwd}
          spellCheck={false}
          onChange={(e) => setPathInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              const target = pathInput.trim();
              if (target && target.startsWith('/')) void load(target);
              else setPathInput(cwd);
            } else if (e.key === 'Escape') {
              setPathInput(cwd);
              (e.target as HTMLInputElement).blur();
            }
          }}
          onBlur={() => setPathInput(cwd)}
        />
        <button
          className="icon-btn"
          data-tip={t('common.refresh')}
          aria-label={t('common.refresh')}
          onClick={() => void load(cwd)}
          disabled={loading}
        >
          <RefreshIcon size={14} />
        </button>
      </div>

      <div className="filepicker-body">
        {loading && <div className="sftp-status">{t('common.loading')}</div>}
        {!loading && error && <div className="sftp-status err">{error}</div>}
        {!loading && !error && (
          <div className="sftp-list">
            {cwd !== '/' && (
              <div className="sftp-row" onClick={() => void load(parentPath(cwd))}>
                <FolderIcon size={15} />
                <span className="sftp-name">..</span>
              </div>
            )}
            {entries.map((entry) => {
              const full = joinPath(cwd, entry.name);
              const active = mode === 'file' && !entry.is_dir && selected.has(full);
              const staticFile = mode === 'dir' && !entry.is_dir;
              return (
                <div
                  key={entry.name}
                  className={`sftp-row${active ? ' active' : ''}${staticFile ? ' static' : ''}`}
                  onClick={() => {
                    if (entry.is_dir) enterDir(entry.name);
                    else if (mode === 'file') toggleFile(full);
                  }}
                  onDoubleClick={() => {
                    if (mode === 'file' && !entry.is_dir) {
                      onPickFiles([full]);
                      onClose();
                    }
                  }}
                >
                  {entry.is_dir ? <FolderIcon size={15} /> : <FileIcon size={15} />}
                  <span className="sftp-name">{entry.name}</span>
                  {active && (
                    <span className="pick-check">
                      <CheckIcon size={12} />
                    </span>
                  )}
                  <span className="sftp-size">
                    {entry.is_dir ? '—' : formatBytes(entry.size)}
                  </span>
                  <span className="sftp-mtime">{formatMtime(entry.mtime)}</span>
                </div>
              );
            })}
            {entries.length === 0 && (
              <div className="sftp-status">{t('filePicker.empty')}</div>
            )}
          </div>
        )}
      </div>

      <div className="filepicker-foot">
        <span className="filepicker-picked" title={mode === 'dir' ? cwd : undefined}>
          {mode === 'dir'
            ? t('sftp.pickFolderHint')
            : selected.size > 0
              ? t('sftp.pickedFiles', { n: selected.size })
              : t('sftp.pickFilesHint')}
        </span>
        <div className="tool-actions">
          <button className="btn primary small" onClick={confirm} disabled={confirmDisabled}>
            {mode === 'dir'
              ? t('sftp.downloadFolderCurrent')
              : selected.size > 1
                ? t('sftp.downloadCount', { n: selected.size })
                : t('sftp.download')}
          </button>
          <button className="btn ghost small" onClick={onClose}>
            {t('common.cancel')}
          </button>
        </div>
      </div>
    </Modal>
  );
}
