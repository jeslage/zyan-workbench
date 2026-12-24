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

// Prussian-blue shadows, saturated cyan-blue midtones, pale paper highlights.
export const CYANOTYPE = { duotone: 1, duoDark: '#06213f', duoMid: '#1f6a9e', duoLight: '#e6f2f1' } as const

export const TRAILS_DEFAULTS: EffectParams = {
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

export const STYLE_DEFAULTS: Record<Style, EffectParams> = { blob: ZYAN_DEFAULTS, trails: TRAILS_DEFAULTS }

export const STYLES: { id: Style }[] = [{ id: 'blob' }, { id: 'trails' }]

export const PRESETS: Record<string, EffectParams> = {
  Zyan: ZYAN_DEFAULTS,
  'Soft goo': { ...ZYAN_DEFAULTS, blur: 2.6, hardness: 0.35, softness: 0.15, contrast: 2.2, goo: 0.8 },
  'Hard ink': { ...ZYAN_DEFAULTS, blur: 1.1, hardness: 1, softness: 0.01, contrast: 5, goo: 0.2, grain: 0 },
  'Barely there': { ...ZYAN_DEFAULTS, blur: 0.6, hardness: 0.2, contrast: 1.6, goo: 0, wobble: 0 },
  Cyanotype: TRAILS_DEFAULTS,
  'Trails (colour)': { ...TRAILS_DEFAULTS, duotone: 0, blur: 0.7, contrast: 2.4, saturation: 1.4, grain: 0.05, grainSize: 1.5, trailSmear: 0.8 },
  'Rainbow smear': { ...TRAILS_DEFAULTS, duotone: 0, holdFps: 10, trailLength: 0.92, trailMode: 1, trailHue: 12, trailDriftY: -0.3, trailZoom: 1.004, trailSmear: 1.4 },
  'Ghost echo': { ...TRAILS_DEFAULTS, holdFps: 5, trailLength: 0.7, trailMode: 0, trailSmear: 0, contrast: 1.8 },
  'Dark ink': { ...TRAILS_DEFAULTS, holdFps: 8, trailLength: 0.88, trailMode: -0.9, contrast: 3, trailSmear: 0.4 },
  'Zyan duotone': { ...ZYAN_DEFAULTS, duotone: 1 },
  'Neon trails': { ...TRAILS_DEFAULTS, trailLength: 0.9, trailHue: 0, duotone: 1, duoDark: '#12002e', duoMid: '', duoLight: '#ff5fd2' },
}

type NumericKey = { [K in keyof EffectParams]: EffectParams[K] extends number ? K : never }[keyof EffectParams]

export interface Control {
  key: NumericKey
  min: number
  max: number
  step: number
  group: string
  /** Styles this control applies to; omitted = all. */
  styles?: Style[]
}

const B: Style[] = ['blob']
const T: Style[] = ['trails']

export const CONTROLS: Control[] = [
  { group: 'Blob shape', styles: B, key: 'blur', min: 0, max: 6, step: 0.05 },
  { group: 'Blob shape', styles: B, key: 'threshold', min: 0, max: 1, step: 0.01 },
  { group: 'Blob shape', styles: B, key: 'softness', min: 0.002, max: 0.5, step: 0.002 },
  { group: 'Blob shape', styles: B, key: 'hardness', min: 0, max: 1, step: 0.01 },
  { group: 'Blob shape', styles: B, key: 'goo', min: 0, max: 1, step: 0.01 },
  { group: 'Trails', styles: T, key: 'holdFps', min: 1, max: 24, step: 1 },
  { group: 'Trails', styles: T, key: 'trailLength', min: 0, max: 0.98, step: 0.01 },
  { group: 'Trails', styles: T, key: 'trailMode', min: -1, max: 1, step: 0.01 },
  { group: 'Trails', styles: T, key: 'blur', min: 0, max: 6, step: 0.05 },
  { group: 'Trail motion', styles: T, key: 'trailDriftX', min: -1, max: 1, step: 0.01 },
  { group: 'Trail motion', styles: T, key: 'trailDriftY', min: -1, max: 1, step: 0.01 },
  { group: 'Trail motion', styles: T, key: 'trailZoom', min: 0.95, max: 1.05, step: 0.001 },
  { group: 'Trail motion', styles: T, key: 'trailSmear', min: 0, max: 4, step: 0.05 },
  { group: 'Trail motion', styles: T, key: 'trailHue', min: -45, max: 45, step: 1 },
  { group: 'Contrast', key: 'contrast', min: 0.5, max: 8, step: 0.05 },
  { group: 'Contrast', key: 'midpoint', min: 0, max: 1, step: 0.01 },
  { group: 'Contrast', key: 'gamma', min: 0.3, max: 3, step: 0.01 },
  { group: 'Colour', key: 'saturation', min: 0, max: 3, step: 0.01 },
  { group: 'Colour', key: 'hueShift', min: -180, max: 180, step: 1 },
  { group: 'Colour', key: 'colorKeep', min: 0, max: 1, step: 0.01 },
  { group: 'Duotone', key: 'duotone', min: 0, max: 1, step: 0.01 },
  { group: 'Texture', key: 'grain', min: 0, max: 0.3, step: 0.005 },
  { group: 'Texture', key: 'grainSize', min: 1, max: 6, step: 0.1 },
  { group: 'Motion', styles: B, key: 'temporal', min: 0, max: 0.95, step: 0.01 },
  { group: 'Motion', styles: B, key: 'wobble', min: 0, max: 1, step: 0.01 },
]

export const controlsFor = (style: Style) => CONTROLS.filter((c) => !c.styles || c.styles.includes(style))
