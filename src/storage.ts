/**
 * Small persisted stores. In the desktop app each one is a JSON file in the app's data folder
 * (`~/Library/Application Support/zyan/data/`), because browser storage is tied to the page's origin
 * and the app's local server gets a new port on every launch.
 */
export type StoreName = 'presets' | 'settings' | 'recentColors'

/** Where the same data lived before it moved to files; read as a fallback so nothing is lost. */
const LEGACY: Record<StoreName, string> = { presets: 'zyan.presets.v1', settings: 'zyan.lang', recentColors: 'zyan.recentColors.v1' }

export function readStore(name: StoreName): string | null {
  try {
    const text = window.zyan?.storage.read(name)
    if (text != null) return text
  } catch { /* fall through to the legacy copy */ }
  try { return localStorage.getItem(LEGACY[name]) } catch { return null }
}

/** Resolves to false when the data could not be saved. */
export function writeStore(name: StoreName, text: string): boolean {
  try {
    if (window.zyan) return window.zyan.storage.write(name, text)
  } catch { /* fall through */ }
  try {
    localStorage.setItem(LEGACY[name], text)
    return true
  } catch {
    return false
  }
}
