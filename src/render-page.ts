// Runs inside headless Chrome. Pulls decoded frames from the server, pushes them through the
// same ZyanRenderer the live preview uses, and posts the result back for encoding.
import { ZyanRenderer } from './effect/renderer'
import type { EffectParams } from './effect/params'

interface Config { params: EffectParams; width: number; height: number; fps: number }

declare global {
  interface Window { __zyan: { done: boolean; error?: string } }
}

async function main() {
  const job = new URLSearchParams(location.search).get('job')
  const base = `/api/jobs/${job}`
  const cfg = (await (await fetch(`${base}/config`)).json()) as Config

  const canvas = document.createElement('canvas')
  document.body.append(canvas)
  const r = new ZyanRenderer(canvas)
  r.maxWidth = Infinity

  const out = new Uint8Array(cfg.width * cfg.height * 4)
  for (let i = 0; ; i++) {
    const res = await fetch(`${base}/frame`)
    if (res.status === 204) break
    if (!res.ok) throw new Error(`frame fetch failed: ${res.status}`)
    const frame = new Uint8Array(await res.arrayBuffer())
    r.renderRaw(frame, cfg.width, cfg.height, cfg.params, i / cfg.fps)
    r.readPixels(out)
    const post = await fetch(`${base}/out`, { method: 'POST', body: out, headers: { 'Content-Type': 'application/octet-stream' } })
    if (!post.ok) throw new Error(`out post failed: ${post.status}`)
  }
  window.__zyan.done = true
}

window.__zyan = { done: false }
main().catch((e) => { window.__zyan.error = String(e?.stack ?? e) })
