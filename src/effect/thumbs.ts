import type { EffectParams } from './params'
import { ZyanRenderer } from './renderer'

const W = 192
const H = 120

export interface ThumbSource {
  /** Identifies the picture, so thumbnails can be cached per source. */
  key: string
  canvas: HTMLCanvasElement
}

/** A built-in scene with big colour fields, soft gradients and a few fine details, so every preset has something to show. */
function sampleScene(): HTMLCanvasElement {
  const c = document.createElement('canvas')
  c.width = W * 2
  c.height = H * 2
  const w = c.width
  const h = c.height
  const g = c.getContext('2d')!
  const sky = g.createLinearGradient(0, 0, 0, h)
  sky.addColorStop(0, '#24307d')
  sky.addColorStop(0.5, '#e8714f')
  sky.addColorStop(1, '#ffd37a')
  g.fillStyle = sky
  g.fillRect(0, 0, w, h)
  g.fillStyle = '#fff1c2'
  g.beginPath()
  g.arc(w * 0.68, h * 0.42, h * 0.17, 0, Math.PI * 2)
  g.fill()
  g.fillStyle = '#ffffff'
  for (const [x, y, r] of [[0.1, 0.12, 1.6], [0.22, 0.2, 1.2], [0.35, 0.08, 1.8], [0.5, 0.17, 1.2], [0.88, 0.1, 1.6], [0.93, 0.26, 1.2]]) {
    g.beginPath()
    g.arc(w * x, h * y, r * 1.5, 0, Math.PI * 2)
    g.fill()
  }
  g.strokeStyle = '#2a1840'
  g.lineWidth = 2
  for (const [x, y] of [[0.3, 0.3], [0.38, 0.34], [0.46, 0.28]]) {
    g.beginPath()
    g.moveTo(w * x - 9, h * y)
    g.quadraticCurveTo(w * x - 4, h * y - 7, w * x, h * y)
    g.quadraticCurveTo(w * x + 4, h * y - 7, w * x + 9, h * y)
    g.stroke()
  }
  const hill = (color: string, base: number, amp: number, phase: number) => {
    g.fillStyle = color
    g.beginPath()
    g.moveTo(0, h)
    for (let x = 0; x <= w; x += 6) g.lineTo(x, h * base + Math.sin(x / w * Math.PI * 2 + phase) * amp * h + Math.sin(x / w * 9 + phase) * amp * h * 0.25)
    g.lineTo(w, h)
    g.fill()
  }
  hill('#8a3f78', 0.68, 0.07, 0.4)
  hill('#4a2562', 0.78, 0.06, 2)
  hill('#150f2b', 0.9, 0.04, 4)
  g.fillStyle = '#ffd37a'
  for (let i = 0; i < 6; i++) g.fillRect(w * (0.12 + i * 0.15), h * 0.93, 5, 8)
  return c
}

let sample: ThumbSource | null = null

/** The current frame of the loaded video, or the built-in scene when nothing is loaded. */
export function thumbSource(video: HTMLVideoElement | null, id: string): ThumbSource {
  if (video && video.readyState >= 2 && video.videoWidth) {
    const c = document.createElement('canvas')
    c.width = W * 2
    c.height = H * 2
    // cover-crop to the thumbnail's aspect ratio
    const s = Math.max(c.width / video.videoWidth, c.height / video.videoHeight)
    const dw = video.videoWidth * s
    const dh = video.videoHeight * s
    c.getContext('2d')!.drawImage(video, (c.width - dw) / 2, (c.height - dh) / 2, dw, dh)
    return { key: id, canvas: c }
  }
  return (sample ??= { key: 'sample', canvas: sampleScene() })
}

let renderer: ZyanRenderer | null = null
let out: HTMLCanvasElement | null = null
const cache = new Map<string, string>()

/** Renders the source through a preset's settings. Results are cached per source and settings. */
export function renderThumb(source: ThumbSource, p: EffectParams): string {
  const key = `${source.key}|${JSON.stringify(p)}`
  const hit = cache.get(key)
  if (hit) return hit
  if (!renderer) {
    out = document.createElement('canvas')
    renderer = new ZyanRenderer(out)
  }
  renderer.maxWidth = Infinity
  renderer.resetHistory()
  // Trails build up over several held frames; a still image needs a few steps to show the smear.
  const frames = p.style === 'trails' ? 10 : 1
  for (let i = 0; i < frames; i++) renderer.renderSource(source.canvas, W, H, p, i / p.holdFps, i / p.holdFps)
  const url = out!.toDataURL('image/jpeg', 0.82)
  cache.set(key, url)
  return url
}
