import { useState } from 'react'
import type { EffectParams } from '../effect/params'
import { useT } from '../i18n'
import type { ExportItem, useExports } from './useExports'

interface Props {
  file: File | null
  params: EffectParams
  exports: ReturnType<typeof useExports>
  onNotify: (msg: string) => void
}

const fmtSize = (b: number) => (b > 1e6 ? `${(b / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1e3))} KB`)
const fmtDate = (ms: number, lang: string) => new Date(ms).toLocaleString(lang, { dateStyle: 'short', timeStyle: 'short' })

function Row({ item, onDelete }: { item: ExportItem; onDelete: () => void }) {
  const { t, lang } = useT()
  const meta = [t(`style.${item.style}`), `${item.height}p`, item.fps ? `${item.fps} fps` : null, item.status === 'done' ? fmtSize(item.size) : null, fmtDate(item.createdAt, lang)]
    .filter(Boolean)
    .join(' · ')
  return (
    <li className="export-row">
      <div className="thumb">{item.thumb ? <img src={`/api/exports/${item.id}/thumb`} alt="" /> : <span>{item.status === 'error' ? '!' : '…'}</span>}</div>
      <div className="export-info">
        <div className="export-name" title={item.name}>{item.name}</div>
        <div className="export-meta">{meta}</div>
        {item.status === 'queued' && <div className="export-meta">{t('export.queued', { n: item.queuePosition ?? 1 })}</div>}
        {item.status === 'running' && (
          <div className="bar-track" role="progressbar" aria-valuenow={Math.round(item.progress * 100)}>
            <div style={{ width: `${item.progress * 100}%` }} />
          </div>
        )}
        {item.status === 'error' && <div className="export-error" title={item.error}>{item.error ? t('export.failedWith', { error: item.error.split('\n')[0] }) : t('export.failed')}</div>}
      </div>
      <div className="export-actions">
        {item.status === 'done' && (
          <a className="icon" href={`/api/exports/${item.id}/download`} title={t('export.download')} aria-label={t('export.downloadAria', { name: item.name })}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" width="16" height="16"><path d="M12 4v11" /><path d="m7 11 5 5 5-5" /><path d="M5 20h14" /></svg>
          </a>
        )}
        <button className="icon danger" onClick={onDelete} title={item.status === 'running' || item.status === 'queued' ? t('export.cancel') : t('export.delete')} aria-label={t('export.deleteAria', { name: item.name })}>×</button>
      </div>
    </li>
  )
}

export function ExportTab({ file, params, exports, onNotify }: Props) {
  const { t } = useT()
  const [height, setHeight] = useState(1080)
  const [fps, setFps] = useState(0)
  const [busy, setBusy] = useState(false)

  const start = async () => {
    if (!file) return
    setBusy(true)
    const err = await exports.start(file, params, { height, fps })
    setBusy(false)
    if (err) onNotify(t('export.toast', { error: err }))
  }

  return (
    <div className="export-tab">
      <h3 className="list-title first">{t('export.new')}</h3>
      <div className="field-row">
        <label>
          {t('export.resolution')}
          <select value={height} onChange={(e) => setHeight(+e.target.value)}>
            <option value={720}>720p</option>
            <option value={1080}>1080p</option>
            <option value={1440}>1440p</option>
          </select>
        </label>
        <label>
          {t('export.fps')}
          <select value={fps} onChange={(e) => setFps(+e.target.value)}>
            <option value={0}>{t('export.source')}</option>
            <option value={24}>24</option>
            <option value={30}>30</option>
            <option value={60}>60</option>
          </select>
        </label>
      </div>
      <button className="primary wide" onClick={start} disabled={!file || busy}>{busy ? t('export.uploading') : t('export.button')}</button>
      {!file && <p className="empty">{t('export.needFile')}</p>}

      <h3 className="list-title">{t('export.title')}</h3>
      {exports.offline && (
        <p className="export-error">
          {t('export.offline').split('{cmd}')[0]}<code>npm start</code>{t('export.offline').split('{cmd}')[1]}
        </p>
      )}
      {exports.items.length === 0 && !exports.offline ? (
        <p className="empty">{t('export.empty')}</p>
      ) : (
        <ul className="export-list">
          {exports.items.map((i) => (
            <Row
              key={i.id}
              item={i}
              onDelete={() => {
                const msg = i.status === 'running' || i.status === 'queued' ? t('export.cancelConfirm') : i.status === 'done' ? t('export.deleteConfirm', { name: i.name }) : null
                if (!msg || confirm(msg)) void exports.remove(i.id)
              }}
            />
          ))}
        </ul>
      )}
    </div>
  )
}
