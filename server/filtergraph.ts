import type { EffectParams } from '../src/effect/params.ts'

const n = (x: number) => Number(x.toFixed(5)).toString()

// ffmpeg expression helpers. `val` is the raw plane value; luma is limited range (16..235).
const clip01 = (e: string) => `clip(${e},0,1)`
const smoothstep = (e0: string, e1: string, x: string) =>
  `(st(0,${clip01(`((${x})-(${e0}))/max((${e1})-(${e0}),0.0001)`)});ld(0)*ld(0)*(3-2*ld(0)))`

/** Luma curve mirroring the SHAPE fragment shader in src/effect/shaders.ts. */
function lumaExpr(p: EffectParams, amount: number): string {
  const L = '((val-16)/219)'
  const Lg = `pow(${clip01(L)},${n(1 / p.gamma)})`
  const curveIn = clip01(`((${Lg})-${n(p.midpoint)})*${n(p.contrast)}+0.5`)
  const curve = `(st(1,${curveIn});ld(1)*ld(1)*(3-2*ld(1)))`
  const blob = smoothstep(n(p.threshold - p.softness), n(p.threshold + p.softness), Lg)
  const mixed = `(${curve}*${n(1 - p.hardness)}+(${blob})*${n(p.hardness)})`
  const out = `(${L}*${n(1 - amount)}+${mixed}*${n(amount)})`
  return `16+219*clip(${out},0,1)`
}

export function buildFilterGraph(p: EffectParams, outHeight: number): string {
  const sigma = Math.max((p.blur / 100) * outHeight, 0)
  const chain: string[] = [`scale=-2:${outHeight}`, 'format=yuv444p']

  if (sigma >= 0.05) chain.push(`gblur=sigma=${n(sigma)}:steps=3`)
  chain.push(`lutyuv=y='${lumaExpr(p, 1)}'`)
  if (p.goo > 0) {
    if (sigma * 0.6 >= 0.05) chain.push(`gblur=sigma=${n(sigma * 0.6)}:steps=3`)
    chain.push(`lutyuv=y='${lumaExpr(p, p.goo)}'`)
  }

  // saturation * colour preservation scale chroma around neutral; hue shift is a rotation.
  chain.push(`hue=h=${n(p.hueShift)}:s=${n(Math.min(10, p.saturation * p.colorKeep))}`)

  if (p.grain > 0) chain.push(`noise=alls=${Math.round(p.grain * 255)}:allf=t+u`)

  // The preview uses a recursive blend (out = mix(cur, prev, a)); approximate it with a weighted tmix.
  if (p.temporal > 0.01) {
    const frames = 5
    const w = Array.from({ length: frames }, (_, k) => n((1 - p.temporal) * p.temporal ** k))
    chain.push(`tmix=frames=${frames}:weights='${w.join(' ')}'`)
  }

  chain.push('format=yuv420p')
  return chain.join(',')
}
