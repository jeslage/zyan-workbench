import type { Control } from './types'

/** Controls every style shares: they act on the final look, after the style's own pass. */
export const SHARED_CONTROLS: Control[] = [
  { group: 'Contrast', key: 'contrast', min: 0.5, max: 8, step: 0.05 },
  { group: 'Contrast', key: 'midpoint', min: 0, max: 1, step: 0.01 },
  { group: 'Contrast', key: 'gamma', min: 0.3, max: 3, step: 0.01 },
  { group: 'Colour', key: 'saturation', min: 0, max: 3, step: 0.01 },
  { group: 'Colour', key: 'hueShift', min: -180, max: 180, step: 1 },
  { group: 'Colour', key: 'colorKeep', min: 0, max: 1, step: 0.01 },
  { group: 'Duotone', key: 'duotone', min: 0, max: 1, step: 0.01 },
  { group: 'Texture', key: 'grain', min: 0, max: 0.3, step: 0.005 },
  { group: 'Texture', key: 'grainSize', min: 1, max: 6, step: 0.1 },
]
