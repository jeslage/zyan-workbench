import { useState } from 'react'
import { STYLES, type EffectParams } from '../effect/params'
import { useT } from '../i18n'
import type { SavedPreset } from './usePresets'

interface Props {
  params: EffectParams
  builtIn: Record<string, EffectParams>
  custom: SavedPreset[]
  onLoad: (p: EffectParams) => void
  onSave: (name: string) => boolean
  onRemove: (name: string) => void
  onRename: (name: string, to: string) => boolean
  exists: (name: string) => boolean
  onNotify: (msg: string) => void
}

const same = (a: EffectParams, b: EffectParams) => (Object.keys(a) as (keyof EffectParams)[]).every((k) => a[k] === b[k])

export function PresetsTab({ params, builtIn, custom, onLoad, onSave, onRemove, onRename, exists, onNotify }: Props) {
  const { t } = useT()
  const [name, setName] = useState('')
  const [editing, setEditing] = useState<string | null>(null)
  const [draft, setDraft] = useState('')
  const trimmed = name.trim()
  const overwrite = trimmed !== '' && exists(trimmed)

  const save = () => {
    if (!trimmed) return
    const ok = onSave(trimmed)
    onNotify(ok ? (overwrite ? t('presets.updated') : t('presets.saved')) : t('presets.sessionOnly'))
    setName('')
  }
  const commitRename = () => {
    if (editing && draft.trim() && draft.trim() !== editing && !onRename(editing, draft)) onNotify(t('presets.nameUsed'))
    setEditing(null)
  }

  return (
    <div className="presets-tab">
      <form className="save-row" onSubmit={(e) => { e.preventDefault(); save() }}>
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t('presets.placeholder')}
          maxLength={40}
          aria-label={t('presets.nameAria')}
        />
        <button type="submit" className="primary" disabled={!trimmed}>{overwrite ? t('presets.update') : t('presets.save')}</button>
      </form>

      <h3 className="list-title">{t('presets.mine')}</h3>
      {custom.length === 0 ? (
        <p className="empty">{t('presets.empty')}</p>
      ) : (
        <ul className="preset-list">
          {custom.map((p) => (
            <li key={p.name} className={same(p.params, params) ? 'active' : ''}>
              {editing === p.name ? (
                <input
                  className="rename"
                  autoFocus
                  value={draft}
                  maxLength={40}
                  onChange={(e) => setDraft(e.target.value)}
                  onBlur={commitRename}
                  onKeyDown={(e) => { if (e.key === 'Enter') commitRename(); if (e.key === 'Escape') setEditing(null) }}
                />
              ) : (
                <button className="preset-name" onClick={() => onLoad(p.params)} title={t('presets.load')}>{p.name}</button>
              )}
              {editing !== p.name && <span className="style-tag">{t(`style.${p.params.style}`)}</span>}
              <button className="icon" title={t('presets.overwrite')} aria-label={t('presets.overwriteAria', { name: p.name })}
                onClick={() => { onSave(p.name); onNotify(t('presets.updated')) }}>⤓</button>
              <button className="icon" title={t('presets.rename')} aria-label={t('presets.renameAria', { name: p.name })}
                onClick={() => { setEditing(p.name); setDraft(p.name) }}>✎</button>
              <button className="icon danger" title={t('presets.delete')} aria-label={t('presets.deleteAria', { name: p.name })}
                onClick={() => { if (confirm(t('presets.deleteConfirm', { name: p.name }))) onRemove(p.name) }}>×</button>
            </li>
          ))}
        </ul>
      )}

      {STYLES.map((st) => (
        <div key={st.id}>
          <h3 className="list-title">{t('presets.builtIn', { style: t(`style.${st.id}`) })}</h3>
          <ul className="preset-list">
            {Object.entries(builtIn).filter(([, p]) => p.style === st.id).map(([n, p]) => (
              <li key={n} className={same(p, params) ? 'active' : ''}>
                <button className="preset-name" onClick={() => onLoad(p)}>{t(`preset.${n}`)}</button>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </div>
  )
}
