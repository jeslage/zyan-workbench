// Dev-only page (parity.html): the WebGL side of the comparison with src-tauri/src/render.rs.
// The synthetic input must stay identical to `frame()` in src-tauri/examples/parity.rs.
import { ZyanRenderer } from './effect/renderer'
import { PRESETS } from './effect/styles'

const W = 320
const H = 180
const FPS = 30
const FRAMES = 4

/** `& 255` truncates the float sums on purpose; the Rust side does the same. */
function frame(i: number) {
  const d = new Uint8Array(W * H * 4)
  const cx = 60 + i * 40
  const cy = 90 + (i % 2) * 20
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
    const o = (y * W + x) * 4
    const inside = (x - cx) ** 2 + (y - cy) ** 2 < 40 * 40
    d[o] = inside ? 250 : ((x * 255) / W + i * 20) & 255
    d[o + 1] = inside ? 220 : ((y * 255) / H) & 255
    d[o + 2] = inside ? 60 : ((x + y) * 2 + i * 7) & 255
    d[o + 3] = 255
  }
  return d
}

const b64 = (a: Uint8Array) => {
  let s = ''
  for (let i = 0; i < a.length; i += 8192) s += String.fromCharCode(...a.subarray(i, i + 8192))
  return btoa(s)
}

const canvas = document.createElement('canvas')
const r = new ZyanRenderer(canvas)
r.maxWidth = Infinity
const out = new Uint8Array(W * H * 4)
const result: Record<string, { params: unknown; frames: string[] }> = {}
for (const [name, params] of Object.entries(PRESETS)) {
  r.resetHistory()
  const frames: string[] = []
  for (let i = 0; i < FRAMES; i++) {
    r.renderRaw(frame(i), W, H, params, i / FPS)
    r.readPixels(out) // bottom row first, which is what the Rust example expects
    frames.push(b64(out))
  }
  result[name] = { params, frames }
}
const link = document.createElement('a')
link.href = URL.createObjectURL(new Blob([JSON.stringify({ result })], { type: 'application/json' }))
link.download = 'golden.json'
link.textContent = 'Download golden.json'
document.getElementById('status')!.replaceChildren(link)
