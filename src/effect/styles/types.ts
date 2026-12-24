import type { EffectParams, Style } from '../params'

export interface Target { tex: WebGLTexture; fbo: WebGLFramebuffer }
export type Prog = { p: WebGLProgram; u: Record<string, WebGLUniformLocation | null> }

type NumericKey = { [K in keyof EffectParams]: EffectParams[K] extends number ? K : never }[keyof EffectParams]

/** One slider in the controls panel. `group` is also the i18n key prefix (`control.<group>.<key>.label|info`). */
export interface Control {
  key: NumericKey
  min: number
  max: number
  step: number
  group: string
}

/** What the renderer offers a style: GL access, scratch buffers and the shared blur / contrast passes. */
export interface Gfx {
  readonly gl: WebGL2RenderingContext
  /** Size of the frame being rendered, in pixels. */
  readonly w: number
  readonly h: number
  /** The current source frame. */
  readonly src: WebGLTexture
  /** Scratch targets. `blur()` leaves its result in `b`; `shape()` writes wherever you point it. */
  readonly a: Target
  readonly b: Target
  program(frag: string): Prog
  /** A new render target at the current frame size. */
  target(): Target
  pass(prog: Prog, out: Target | null, bind: Record<string, WebGLTexture>): void
  draw(): void
  /** Separable Gaussian blur of `input`, result in `b`. */
  blur(input: WebGLTexture, sigma: number, time: number, wobble: number): void
  /** Contrast curve + optional blob threshold (see SHAPE in shaders.ts), drawn into `out`. */
  shape(input: WebGLTexture, out: Target, p: EffectParams, amount: number): void
}

/** A style's per-renderer state (history buffers, extra shader programs) and its per-frame work. */
export interface StyleRuntime {
  /** The frame size changed: reallocate buffers (this also forgets history). */
  resize(): void
  /** Forget accumulated frames, e.g. after switching style. */
  reset(): void
  /**
   * Produces the look for one frame. Returns the texture the shared final pass
   * (duotone, grain, compare split) composites. `mediaTime` is the video clock in seconds.
   */
  render(p: EffectParams, time: number, mediaTime: number): WebGLTexture
}

/** Everything that defines a style. To add one: create a module with a StyleDef, register it in `styles/index.ts`. */
export interface StyleDef {
  id: Style
  /** Complete settings for this style; also what "reset all" restores. */
  defaults: EffectParams
  /** The panel's controls in display order, already grouped. */
  controls: Control[]
  presets: Record<string, EffectParams>
  /** Frames a still image needs to show the look (preset thumbnails); default 1. */
  thumbFrames?: number
  create(gfx: Gfx): StyleRuntime
}
