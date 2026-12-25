import { useCallback, useState } from 'react'
import { ZYAN_DEFAULTS, type EffectParams } from '../effect/params'
import { readStore, writeStore } from '../storage'

export interface SavedPreset { name: string; params: EffectParams }

function load(): SavedPreset[] {
  try {
    const raw = JSON.parse(readStore('presets') ?? '[]')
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
  return writeStore('presets', JSON.stringify(list, null, 2))
}

export function usePresets() {
  const [presets, setPresets] = useState<SavedPreset[]>(load)

  const update = useCallback((next: SavedPreset[]) => {
    setPresets(next)
    return persist(next)
  }, [])

  /** Saves under `name`, replacing an existing preset with the same name (case-insensitive). */
  /** Resolves to false when the preset could not be written to disk (it still lives for this session). */
  const save = (name: string, params: EffectParams) => {
    const n = name.trim()
    const rest = presets.filter((p) => p.name.toLowerCase() !== n.toLowerCase())
    return update([...rest, { name: n, params }])
  }
  const remove = (name: string) => void update(presets.filter((p) => p.name !== name))
  const rename = (name: string, to: string) => {
    const n = to.trim()
    if (!n || presets.some((p) => p.name !== name && p.name.toLowerCase() === n.toLowerCase())) return false
    void update(presets.map((p) => (p.name === name ? { ...p, name: n } : p)))
    return true
  }
  const exists = (name: string) => presets.some((p) => p.name.toLowerCase() === name.trim().toLowerCase())

  return { presets, save, remove, rename, exists }
}
