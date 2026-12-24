import type { EffectParams, Style } from '../params'
import { blob } from './blob'
import { trails } from './trails'
import type { StyleDef } from './types'

export type { Control, Gfx, StyleDef, StyleRuntime } from './types'

/** Every style. Typed against `Style`, so a new id in params.ts won't compile until it is registered here. */
const REGISTRY: Record<Style, StyleDef> = { blob, trails }

/** In display order (the style switch in the panel). */
export const STYLES: StyleDef[] = Object.values(REGISTRY)

export const styleDef = (id: Style): StyleDef => REGISTRY[id]

/** All built-in presets, grouped by style. */
export const PRESETS: Record<string, EffectParams> = Object.assign({}, ...STYLES.map((s) => s.presets))
