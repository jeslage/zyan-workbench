import { useCallback, useEffect, useState } from 'react'
import type { EffectParams } from '../effect/params'

export interface ExportItem {
  id: string
  name: string
  createdAt: number
  status: 'queued' | 'running' | 'done' | 'error'
  /** 1-based place in the waiting line, while status is 'queued'. */
  queuePosition?: number
  progress: number
  error?: string
  engine: 'webgl' | 'ffmpeg-filters'
  style: EffectParams['style']
  height: number
  fps: number
  size: number
  thumb: boolean
}

export function useExports() {
  const [items, setItems] = useState<ExportItem[]>([])
  const [offline, setOffline] = useState(false)

  const refresh = useCallback(async () => {
    try {
      const res = await fetch('/api/exports')
      if (!res.ok) throw new Error(String(res.status))
      setItems(await res.json())
      setOffline(false)
    } catch {
      setOffline(true)
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  // Poll for progress only while something is rendering.
  const running = items.some((i) => i.status === 'running' || i.status === 'queued')
  useEffect(() => {
    if (!running) return
    const t = setInterval(refresh, 800)
    return () => clearInterval(t)
  }, [running, refresh])

  /** Resolves to an error message, or null on success. */
  const start = async (file: File, params: EffectParams, opts: { height: number; fps: number }) => {
    try {
      const body = new FormData()
      body.append('video', file)
      body.append('params', JSON.stringify(params))
      body.append('height', String(opts.height))
      body.append('fps', String(opts.fps))
      const res = await fetch('/api/render', { method: 'POST', body })
      if (!res.ok) return (await res.json().catch(() => null))?.error ?? `Server returned ${res.status}`
      await refresh()
      return null
    } catch (e) {
      return e instanceof Error ? e.message : String(e)
    }
  }

  const remove = async (id: string) => {
    await fetch(`/api/exports/${id}`, { method: 'DELETE' }).catch(() => {})
    await refresh()
  }

  const active = items.find((i) => i.status === 'running')
  return { items, offline, start, remove, activeProgress: active?.progress ?? null }
}
