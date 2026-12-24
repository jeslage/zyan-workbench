import { ScrollArea } from '@base-ui/react/scroll-area'
import { useRef, useState, type RefObject } from 'react'
import { controlsFor, STYLE_DEFAULTS, STYLES, type EffectParams, type Style } from '../effect/params'
import { ColorPicker } from './ColorPicker'
import { ExportTab } from './ExportTab'
import { PresetsTab } from './PresetsTab'
import { LANGS, useT } from '../i18n'
import { Slider } from './Slider'
import { useExport } from './useExports'
import { usePresets } from './usePresets'

/** The straight blend of two #rrggbb colours, i.e. what an automatic midtone renders as. */
const autoMid = (a: string, b: string) =>
  '#' + [1, 3, 5].map((i) => Math.round((parseInt(a.slice(i, i + 2), 16) + parseInt(b.slice(i, i + 2), 16)) / 2).toString(16).padStart(2, '0')).join('')

const ICON = { fill: 'none', stroke: 'currentColor', strokeWidth: 1.8, strokeLinecap: 'round', strokeLinejoin: 'round', width: 16, height: 16 } as const

interface Props {
  params: EffectParams
  onChange: (p: EffectParams) => void
  presets: Record<string, EffectParams>
  file: File | null
  videoRef: RefObject<HTMLVideoElement | null>
}

export function ControlsPanel({ params, onChange, presets, file, videoRef }: Props) {
  const { t, lang, setLang } = useT()
  const visible = controlsFor(params.style)
  const groups = [...new Set(visible.map((c) => c.group))]
  const defaults = STYLE_DEFAULTS[params.style]
  // remembers each style's last settings so flipping styles doesn't lose tweaks
  const memory = useRef<Partial<Record<Style, EffectParams>>>({})
  const switchStyle = (s: Style) => {
    if (s === params.style) return
    memory.current[params.style] = params
    onChange(memory.current[s] ?? STYLE_DEFAULTS[s])
  }
  const [closed, setClosed] = useState<Record<string, boolean>>({})
  const [tab, setTab] = useState<'controls' | 'presets' | 'export'>('controls')
  const exp = useExport()
  const { presets: custom, save, remove, rename, exists } = usePresets()
  const [toast, setToast] = useState('')
  const flash = (m: string) => {
    setToast(m)
    setTimeout(() => setToast(''), 1400)
  }
  const tabLabel = (id: 'controls' | 'presets' | 'export') =>
    id === 'controls' ? t('tab.controls')
      : id === 'presets' ? `${t('tab.presets')}${custom.length ? ` · ${custom.length}` : ''}`
      : `${t('tab.export')}${exp.progress !== null ? ` · ${Math.round(exp.progress * 100)}%` : ''}`
  return (
    <ScrollArea.Root className="panel" render={<aside />}>
      <ScrollArea.Viewport className="panel-viewport">
        <div className="tabs" role="tablist">
          {(['controls', 'presets', 'export'] as const).map((id) => (
            <button key={id} role="tab" aria-selected={tab === id} className={tab === id ? 'on' : ''} onClick={() => setTab(id)}>
              {tabLabel(id)}
            </button>
          ))}
          <div className="lang-switch" role="group" aria-label={t('lang.label')}>
            {LANGS.map((l) => (
              <button key={l} className={lang === l ? 'on' : ''} aria-pressed={lang === l} onClick={() => setLang(l)}>
                {l.toUpperCase()}
              </button>
            ))}
          </div>
        </div>

        {tab === 'controls' && (
          <div className="toolbar">
            <div className="style-switch" role="radiogroup" aria-label={t('style.label')}>
              {STYLES.map((st) => (
                <button key={st.id} role="radio" aria-checked={params.style === st.id} className={params.style === st.id ? 'on' : ''} onClick={() => switchStyle(st.id)}>
                  {t(`style.${st.id}`)}
                </button>
              ))}
            </div>
            <div className="tools">
            <button className="icon" title={t('tool.resetAll')} aria-label={t('tool.resetAll')} onClick={() => onChange(defaults)}>
              <svg viewBox="0 0 24 24" {...ICON}><path d="M3 12a9 9 0 1 0 3-6.7" /><path d="M3 4v5h5" /></svg>
            </button>
            <button
              className="icon"
              title={t('tool.copy')}
              aria-label={t('tool.copy')}
              onClick={() => navigator.clipboard.writeText(JSON.stringify(params, null, 2)).then(() => flash(t('tool.copied')), () => flash(t('tool.copyFailed')))}
            >
              <svg viewBox="0 0 24 24" {...ICON}><rect x="9" y="9" width="11" height="11" rx="2" /><path d="M5 15V6a2 2 0 0 1 2-2h9" /></svg>
            </button>
            <button
              className="icon"
              title={t('tool.paste')}
              aria-label={t('tool.paste')}
              onClick={async () => {
                try { onChange({ ...params, ...JSON.parse(await navigator.clipboard.readText()) }); flash(t('tool.pasted')) }
                catch { flash(t('tool.invalidJson')) }
              }}
            >
              <svg viewBox="0 0 24 24" {...ICON}><rect x="5" y="4" width="14" height="17" rx="2" /><path d="M9 4h6v3H9z" /><path d="M9 13h6M9 17h4" /></svg>
            </button>
            </div>
          </div>
        )}

        {tab === 'presets' && (
          <PresetsTab
            params={params}
            builtIn={presets}
            custom={custom}
            onLoad={onChange}
            onSave={(name) => save(name, params)}
            onRemove={remove}
            onRename={rename}
            exists={exists}
            onNotify={flash}
            videoRef={videoRef}
            fileKey={file ? `${file.name}:${file.size}:${file.lastModified}` : 'sample'}
          />
        )}

        {tab === 'export' && <ExportTab file={file} params={params} exp={exp} onNotify={flash} />}

        {tab === 'controls' && groups.map((g) => (
          <section key={g} className="group">
            <button className="group-head" onClick={() => setClosed({ ...closed, [g]: !closed[g] })} aria-expanded={!closed[g]}>
              <span className={closed[g] ? 'chev' : 'chev open'}>›</span>
              {t(`group.${g}`)}
            </button>
            {!closed[g] && (
              <div className="group-body">
                {visible.filter((c) => c.group === g).map((c) => (
                  <Slider
                    key={`${c.group}-${c.key}`}
                    label={t(`control.${c.group}.${c.key}.label`)}
                    value={params[c.key]}
                    min={c.min}
                    max={c.max}
                    step={c.step}
                    defaultValue={defaults[c.key]}
                    info={t(`control.${c.group}.${c.key}.info`)}
                    onChange={(v) => onChange({ ...params, [c.key]: v })}
                  />
                ))}
                {g === 'Duotone' && (
                  <div className={params.duotone > 0 ? 'duo-colors' : 'duo-colors off'}>
                    <ColorPicker label={t('duo.shadows')} value={params.duoDark} onChange={(c) => onChange({ ...params, duoDark: c })} />
                    <ColorPicker
                      label={t('duo.midtones')}
                      value={params.duoMid || autoMid(params.duoDark, params.duoLight)}
                      auto={!params.duoMid}
                      onChange={(c) => onChange({ ...params, duoMid: c })}
                      onReset={() => onChange({ ...params, duoMid: '' })}
                    />
                    <ColorPicker label={t('duo.highlights')} value={params.duoLight} onChange={(c) => onChange({ ...params, duoLight: c })} />
                    <button className="icon" title={t('duo.swap')} aria-label={t('duo.swap')} onClick={() => onChange({ ...params, duoDark: params.duoLight, duoLight: params.duoDark })}>⇄</button>
                  </div>
                )}
              </div>
            )}
          </section>
        ))}
        {toast && <div className="toast">{toast}</div>}
      </ScrollArea.Viewport>
      <ScrollArea.Scrollbar className="scrollbar">
        <ScrollArea.Thumb className="scrollbar-thumb" />
      </ScrollArea.Scrollbar>
    </ScrollArea.Root>
  )
}
