import { useCallback, useEffect, useState } from 'react'
import type { EffectParams } from '../effect/params'
import { cancelExport, chooseExportPath, exportState, onExportState, startExport, type ExportState, type SourceFile } from '../native'

export type { ExportState }

const IDLE: ExportState = { status: 'idle', progress: 0, name: '', outputPath: '' }

export function useExport() {
  const [state, setState] = useState<ExportState>(IDLE)

  useEffect(() => {
    let stop = false
    let unlisten: (() => void) | undefined
    void onExportState((s) => setState({ ...IDLE, ...s })).then((u) => (stop ? u() : (unlisten = u)))
    // an export keeps running in the app while the panel is closed, so pick up where it is
    void exportState().then((s) => !stop && setState({ ...IDLE, ...s })).catch(() => {})
    return () => {
      stop = true
      unlisten?.()
    }
  }, [])

  const running = state.status === 'running'

  /** Asks where to save, then renders there. Resolves to an error message, or null on success or cancel. */
  const start = useCallback(async (file: SourceFile, params: EffectParams, opts: { height: number; fps: number }) => {
    try {
      const outputPath = await chooseExportPath(file.name)
      if (!outputPath) return null
      setState({ ...IDLE, ...(await startExport({ inputPath: file.path, outputPath, params, height: opts.height, fps: opts.fps })) })
      return null
    } catch (e) {
      return e instanceof Error ? e.message : String(e)
    }
  }, [])

  /** Cancels a running export, or clears a finished one. */
  const dismiss = async () => {
    await cancelExport().catch(() => {})
    setState(IDLE)
  }

  return { state, start, dismiss, progress: running ? state.progress : null }
}
