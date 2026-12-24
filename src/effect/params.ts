export type Style = 'blob' | 'trails'

export interface EffectParams {
  style: Style
  // Blob shape
  blur: number // % of frame height
  threshold: number // 0..1
  softness: number // 0..0.5, edge softness of the blob rim
  hardness: number // 0..1, mix between contrast curve and hard blob mask
  goo: number // 0..1, strength of the second blur+threshold pass
  // Contrast
  contrast: number
  midpoint: number
  gamma: number
  // Colour
  saturation: number
  hueShift: number // degrees
  colorKeep: number // 0 = luma only, 1 = full original colour
  // Texture
  grain: number
  grainSize: number
  // Motion (blob)
  temporal: number // 0..0.95 frame blending
  wobble: number // 0..1 time-based warp
  // Trails
  holdFps: number // how often a new source frame is taken
  trailLength: number // 0..0.98, fraction of the trail kept per held frame
  trailMode: number // -1 darken .. 0 blend .. 1 lighten
  trailDriftX: number // -1..1, trail travel per held frame (2% of frame at 1)
  trailDriftY: number
  trailZoom: number // per held frame, 1 = none
  trailSmear: number // px, softens the trail each step
  trailHue: number // degrees of hue rotation per held frame
  // Duotone (applies to both styles)
  duotone: number // 0 = off .. 1 = fully mapped to the two colours
  duoDark: string // #rrggbb, colour for shadows
  duoLight: string // #rrggbb, colour for highlights
  duoMid: string // #rrggbb midtone, or '' for an automatic blend of the other two
}

/** Complete default settings (the blob style's); styles and saved presets are layered over it. */
export const ZYAN_DEFAULTS: EffectParams = {
  style: 'blob',
  blur: 1.6,
  threshold: 0.5,
  softness: 0.04,
  hardness: 0.7,
  goo: 0.5,
  contrast: 3.2,
  midpoint: 0.5,
  gamma: 1,
  saturation: 1.3,
  hueShift: 0,
  colorKeep: 1,
  grain: 0.04,
  grainSize: 1.5,
  temporal: 0.35,
  wobble: 0.15,
  holdFps: 8,
  trailLength: 0.86,
  trailMode: 0.85,
  trailDriftX: 0,
  trailDriftY: 0,
  trailZoom: 1,
  trailSmear: 0.8,
  trailHue: 0,
  duotone: 0,
  duoDark: '#0a0a0a',
  duoLight: '#7b8cff',
  duoMid: '',
}
