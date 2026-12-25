import { useState } from 'react'
import type { EffectParams } from '../effect/params'
import { useT } from '../i18n'
import { showInFolder, type SourceFile } from '../native'
import type { useExport } from './useExports'

interface Props {
  file: SourceFile | null
  params: EffectParams
  exp: ReturnType<typeof useExport>
  onNotify: (msg: string) => void
}

export function ExportTab({ file, params, exp, onNotify }: Props) {
  const { t } = useT()
  const [height, setHeight] = useState(1080)
  const [fps, setFps] = useState(0)
  const [choosing, setChoosing] = useState(false)
  const { state } = exp
  const running = state.status === 'running'

  const start = async () => {
    if (!file) return
    setChoosing(true)
    const err = await exp.start(file, params, { height, fps })
    setChoosing(false)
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
      <button className="primary wide" onClick={start} disabled={!file || choosing || running}>{t('export.button')}</button>
      {!file && <p className="empty">{t('export.needFile')}</p>}

      {state.status !== 'idle' && (
        <div className="export-status">
          <div className={state.status === 'error' ? 'export-error' : 'export-name'} title={state.outputPath}>
            {running
              ? t('export.running', { name: state.name, n: Math.round(state.progress * 100) })
              : state.status === 'done'
                ? t('export.saved', { file: state.outputPath.split('/').pop() ?? '' })
                : t('export.failedWith', { error: (state.error ?? '').split('\n')[0] })}
          </div>
          {running && (
            <div className="bar-track" role="progressbar" aria-valuenow={Math.round(state.progress * 100)}>
              <div style={{ width: `${state.progress * 100}%` }} />
            </div>
          )}
          <div className="export-buttons">
            {state.status === 'done' && <button onClick={() => void showInFolder(state.outputPath)}>{t('export.showInFinder')}</button>}
            <button onClick={() => void exp.dismiss()}>{running ? t('export.cancel') : t('export.dismiss')}</button>
          </div>
        </div>
      )}
    </div>
  )
}
