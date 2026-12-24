import { ZYAN_DEFAULTS, type EffectParams } from '../params'
import { TRAIL } from '../shaders'
import { SHARED_CONTROLS } from './common'
import type { StyleDef, Target } from './types'

// Prussian-blue shadows, saturated cyan-blue midtones, pale paper highlights.
const CYANOTYPE = { duotone: 1, duoDark: '#06213f', duoMid: '#1f6a9e', duoLight: '#e6f2f1' } as const

const defaults: EffectParams = {
  ...ZYAN_DEFAULTS,
  ...CYANOTYPE,
  style: 'trails',
  blur: 0.9,
  contrast: 2.1,
  saturation: 1,
  grain: 0.055,
  grainSize: 2,
  trailSmear: 1.1,
}

const presets: Record<string, EffectParams> = {
  Cyanotype: defaults,
  'Trails (colour)': { ...defaults, duotone: 0, blur: 0.7, contrast: 2.4, saturation: 1.4, grain: 0.05, grainSize: 1.5, trailSmear: 0.8 },
  'Rainbow smear': { ...defaults, duotone: 0, holdFps: 10, trailLength: 0.92, trailMode: 1, trailHue: 12, trailDriftY: -0.3, trailZoom: 1.004, trailSmear: 1.4 },
  'Ghost echo': { ...defaults, holdFps: 5, trailLength: 0.7, trailMode: 0, trailSmear: 0, contrast: 1.8 },
  'Dark ink': { ...defaults, holdFps: 8, trailLength: 0.88, trailMode: -0.9, contrast: 3, trailSmear: 0.4 },
  'Neon trails': { ...defaults, trailLength: 0.9, trailHue: 0, duotone: 1, duoDark: '#12002e', duoMid: '', duoLight: '#ff5fd2' },
}

/**
 * Low-frame-rate trails. A new source frame is folded into the trail buffer only when the media clock
 * crosses a `holdFps` boundary, so the look depends on media time, not on display refresh or export fps.
 * The blur / contrast / colour look is then applied live to the buffer.
 */
export const trails: StyleDef = {
  id: 'trails',
  defaults,
  presets,
  // a still image needs a few held frames before the smear shows
  thumbFrames: 10,
  controls: [
    { group: 'Trails', key: 'holdFps', min: 1, max: 24, step: 1 },
    { group: 'Trails', key: 'trailLength', min: 0, max: 0.98, step: 0.01 },
    { group: 'Trails', key: 'trailMode', min: -1, max: 1, step: 0.01 },
    { group: 'Trails', key: 'blur', min: 0, max: 6, step: 0.05 },
    { group: 'Trail motion', key: 'trailDriftX', min: -1, max: 1, step: 0.01 },
    { group: 'Trail motion', key: 'trailDriftY', min: -1, max: 1, step: 0.01 },
    { group: 'Trail motion', key: 'trailZoom', min: 0.95, max: 1.05, step: 0.001 },
    { group: 'Trail motion', key: 'trailSmear', min: 0, max: 4, step: 0.05 },
    { group: 'Trail motion', key: 'trailHue', min: -45, max: 45, step: 1 },
    ...SHARED_CONTROLS,
  ],
  create(gfx) {
    const prog = gfx.program(TRAIL)
    let trail: [Target, Target] | null = null
    let idx = 0
    let lastTick = -1
    return {
      resize() {
        trail = [gfx.target(), gfx.target()]
        lastTick = -1
      },
      reset() {
        lastTick = -1
      },
      render(p, time, mediaTime) {
        const gl = gfx.gl
        const tick = Math.floor(mediaTime * p.holdFps + 1e-6)
        if (tick !== lastTick) {
          // seeking backwards or far forwards restarts the trail from the new frame
          const reset = lastTick < 0 || tick < lastTick || tick - lastTick > 8
          const next = trail![1 - idx]
          gfx.pass(prog, next, { cur: gfx.src, prev: trail![idx].tex })
          gl.uniform1f(prog.u.decay, p.trailLength)
          gl.uniform1f(prog.u.mode, p.trailMode)
          gl.uniform1f(prog.u.zoom, p.trailZoom)
          gl.uniform1f(prog.u.smear, p.trailSmear)
          gl.uniform1f(prog.u.hueStep, p.trailHue)
          gl.uniform1f(prog.u.reset, reset ? 1 : 0)
          gl.uniform2f(prog.u.drift, p.trailDriftX * 0.02, p.trailDriftY * 0.02)
          gl.uniform2f(prog.u.texel, 1 / gfx.w, 1 / gfx.h)
          gfx.draw()
          idx = 1 - idx
          lastTick = tick
        }
        gfx.blur(trail![idx].tex, (p.blur / 100) * gfx.h, time, 0)
        // hardness 0: contrast curve only, no blob mask
        gfx.shape(gfx.b.tex, gfx.a, { ...p, hardness: 0 }, 1)
        return gfx.a.tex
      },
    }
  },
}
