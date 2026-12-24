import { useCallback, useState } from 'react'
import { ZYAN_DEFAULTS, type EffectParams } from '../effect/params'

const KEY = 'zyan.presets.v1'

export interface SavedPreset { name: string; params: EffectParams }

function load(): SavedPreset[] {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? '[]')
    if (!Array.isArray(raw)) return []
    // Merge with defaults so presets saved before a control was added still load.
    return raw
      .filter((p) => p && typeof p.name === 'string' && p.params && typeof p.params === 'object')
      .map((p) => ({ name: p.name, params: { ...ZYAN_DEFAULTS, ...p.params } }))
  } catch {
    return []
  }
}

function persist(list: SavedPreset[]) {
  try {
    localStorage.setItem(KEY, JSON.stringify(list))
    return true
  } catch {
    return false
  }
}

export function usePresets() {
  const [presets, setPresets] = useState<SavedPreset[]>(load)

  const update = useCallback((next: SavedPreset[]) => {
    setPresets(next)
    return persist(next)
  }, [])

  /** Saves under `name`, replacing an existing preset with the same name (case-insensitive). */
  const save = (name: string, params: EffectParams) => {
    const n = name.trim()
    const rest = presets.filter((p) => p.name.toLowerCase() !== n.toLowerCase())
    return update([...rest, { name: n, params }])
  }
  const remove = (name: string) => update(presets.filter((p) => p.name !== name))
  const rename = (name: string, to: string) => {
    const n = to.trim()
    if (!n || presets.some((p) => p.name !== name && p.name.toLowerCase() === n.toLowerCase())) return false
    return update(presets.map((p) => (p.name === name ? { ...p, name: n } : p)))
  }
  const exists = (name: string) => presets.some((p) => p.name.toLowerCase() === name.trim().toLowerCase())

  return { presets, save, remove, rename, exists }
}
