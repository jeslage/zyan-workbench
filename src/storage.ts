/**
 * Small persisted stores. In the desktop app each one is a JSON file in the app's data folder
 * (`~/Library/Application Support/zyan/data/`), because browser storage is tied to the page's origin
 * and the app's webview origin is not something to rely on.
 *
 * The files are tiny, so they are all read once at startup (`initStorage`) and served from memory;
 * writes update the memory copy first and go to disk in the background, in order.
 */
import { readStoreFile, writeStoreFile } from './native'

export type StoreName = 'presets' | 'settings' | 'recentColors'

const NAMES: StoreName[] = ['presets', 'settings', 'recentColors']

/** Where the same data lived before it moved to files; read as a fallback so nothing is lost. */
const LEGACY: Record<StoreName, string> = { presets: 'zyan.presets.v1', settings: 'zyan.lang', recentColors: 'zyan.recentColors.v1' }

const cache = new Map<StoreName, string>()
let queue: Promise<unknown> = Promise.resolve()

/** Loads every store. Call (and await) once before rendering. */
export async function initStorage() {
  await Promise.all(
    NAMES.map(async (name) => {
      try {
        const text = await readStoreFile(name)
        if (text != null) cache.set(name, text)
      } catch { /* unreadable: fall back to the legacy copy below */ }
    }),
  )
}

export function readStore(name: StoreName): string | null {
  const text = cache.get(name)
  if (text != null) return text
  try { return localStorage.getItem(LEGACY[name]) } catch { return null }
}

/** Updates the stored text now and saves it in the background; resolves to false when it could not be saved. */
export function writeStore(name: StoreName, text: string): Promise<boolean> {
  cache.set(name, text)
  const saved = queue.then(() => writeStoreFile(name, text)).catch(() => false)
  queue = saved
  return saved
}
