import { useCallback, useEffect, useState } from 'react'
import type { EffectParams } from '../effect/params'

export interface ExportState {
  status: 'idle' | 'running' | 'done' | 'error'
  progress: number
  error?: string
  /** Source file name. */
  name: string
  outputPath: string
}

const IDLE: ExportState = { status: 'idle', progress: 0, name: '', outputPath: '' }

export function useExport() {
  const [state, setState] = useState<ExportState>(IDLE)

  const refresh = useCallback(async () => {
    try {
      const res = await fetch('/api/export')
      if (res.ok) setState({ ...IDLE, ...(await res.json()) })
    } catch {
      /* the server lives in the app itself; a failed poll just retries */
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const running = state.status === 'running'
  useEffect(() => {
    if (!running) return
    const t = setInterval(refresh, 500)
    return () => clearInterval(t)
  }, [running, refresh])

  /** Asks where to save, then renders there. Resolves to an error message, or null on success or cancel. */
  const start = async (file: File, params: EffectParams, opts: { height: number; fps: number }) => {
    try {
      const outputPath = await window.zyan.chooseExportPath(file.name)
      if (!outputPath) return null
      const res = await fetch('/api/render', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ inputPath: window.zyan.pathForFile(file), outputPath, params, height: opts.height, fps: opts.fps }),
      })
      if (!res.ok) return (await res.json().catch(() => null))?.error ?? `Server returned ${res.status}`
      await refresh()
      return null
    } catch (e) {
      return e instanceof Error ? e.message : String(e)
    }
  }

  /** Cancels a running export, or clears a finished one. */
  const dismiss = async () => {
    await fetch('/api/export', { method: 'DELETE' }).catch(() => {})
    setState(IDLE)
  }

  return { state, start, dismiss, progress: running ? state.progress : null }
}
