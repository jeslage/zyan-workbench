import { ZYAN_DEFAULTS, type EffectParams } from '../params'
import { TEMPORAL } from '../shaders'
import { SHARED_CONTROLS } from './common'
import type { StyleDef, Target } from './types'

const defaults = ZYAN_DEFAULTS

const presets: Record<string, EffectParams> = {
  Zyan: defaults,
  'Soft goo': { ...defaults, blur: 2.6, hardness: 0.35, softness: 0.15, contrast: 2.2, goo: 0.8 },
  'Hard ink': { ...defaults, blur: 1.1, hardness: 1, softness: 0.01, contrast: 5, goo: 0.2, grain: 0 },
  'Barely there': { ...defaults, blur: 0.6, hardness: 0.2, contrast: 1.6, goo: 0, wobble: 0 },
  'Zyan duotone': { ...defaults, duotone: 1 },
}

/** Blur -> blob threshold -> goo -> temporal smoothing. */
export const blob: StyleDef = {
  id: 'blob',
  defaults,
  presets,
  controls: [
    { group: 'Blob shape', key: 'blur', min: 0, max: 6, step: 0.05 },
    { group: 'Blob shape', key: 'threshold', min: 0, max: 1, step: 0.01 },
    { group: 'Blob shape', key: 'softness', min: 0.002, max: 0.5, step: 0.002 },
    { group: 'Blob shape', key: 'hardness', min: 0, max: 1, step: 0.01 },
    { group: 'Blob shape', key: 'goo', min: 0, max: 1, step: 0.01 },
    ...SHARED_CONTROLS,
    { group: 'Motion', key: 'temporal', min: 0, max: 0.95, step: 0.01 },
    { group: 'Motion', key: 'wobble', min: 0, max: 1, step: 0.01 },
  ],
  create(gfx) {
    const temporal = gfx.program(TEMPORAL)
    let hist: [Target, Target] | null = null
    let histIdx = 0
    let haveHistory = false
    return {
      resize() {
        hist = [gfx.target(), gfx.target()]
        haveHistory = false
      },
      reset() {
        haveHistory = false
      },
      render(p, time) {
        const sigma = (p.blur / 100) * gfx.h
        // blur -> shape (result in `a`)
        gfx.blur(gfx.src, sigma, time, p.wobble)
        gfx.shape(gfx.b.tex, gfx.a, p, 1)
        if (p.goo > 0) {
          gfx.blur(gfx.a.tex, sigma * 0.6, time, 0)
          gfx.shape(gfx.b.tex, gfx.a, p, p.goo)
        }
        // temporal smoothing against the previous frame
        const prev = hist![histIdx]
        const next = hist![1 - histIdx]
        gfx.pass(temporal, next, { cur: gfx.a.tex, prev: prev.tex })
        gfx.gl.uniform1f(temporal.u.mixPrev, haveHistory ? p.temporal : 0)
        gfx.draw()
        histIdx = 1 - histIdx
        haveHistory = true
        return next.tex
      },
    }
  },
}
