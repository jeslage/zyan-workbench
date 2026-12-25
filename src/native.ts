/** The desktop shell (Tauri): everything the page may ask the Rust side to do. */
import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'

/** A video on disk, as chosen in the picker or dropped on the window. */
export interface SourceFile {
  name: string
  path: string
}

export const videoUrl = (f: SourceFile) => convertFileSrc(f.path)

/** Opens the native picker; resolves to null when cancelled. */
export const pickVideo = () => invoke<SourceFile | null>('pick_video')

/** Calls `cb` for a video dropped on the window. Resolves to the function that stops listening. */
export function onVideoDrop(cb: (f: SourceFile) => void) {
  return getCurrentWebview().onDragDropEvent(async (e) => {
    if (e.payload.type !== 'drop') return
    for (const path of e.payload.paths) {
      try {
        return cb(await invoke<SourceFile>('allow_video', { path }))
      } catch { /* not a video: try the next one */ }
    }
  })
}

/** Opens a Save dialog; resolves to the chosen .mp4 path, or null when cancelled. */
export const chooseExportPath = (defaultName: string) => invoke<string | null>('choose_export_path', { defaultName })

export const showInFolder = (path: string) => invoke<void>('reveal', { path })

export interface ExportState {
  status: 'idle' | 'running' | 'done' | 'error'
  progress: number
  error?: string
  /** Source file name. */
  name: string
  outputPath: string
}

export const exportState = () => invoke<ExportState>('export_state')
export const startExport = (args: { inputPath: string; outputPath: string; params: unknown; height: number; fps: number }) => invoke<ExportState>('start_export', args)
export const cancelExport = () => invoke<void>('cancel_export')
/** Fires on every change of the running export (about once per percent). */
export const onExportState = (cb: (s: ExportState) => void) => listen<ExportState>('export:state', (e) => cb(e.payload))

export const readStoreFile = (name: string) => invoke<string | null>('read_store', { name })
export const writeStoreFile = (name: string, text: string) => invoke<boolean>('write_store', { name, text })
