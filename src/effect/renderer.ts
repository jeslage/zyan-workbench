import type { EffectParams, Style } from './params'
import { BLIT, BLUR, SHAPE, VERT } from './shaders'
import { styleDef } from './styles'
import type { Gfx, Prog, StyleRuntime, Target } from './styles/types'

const hexToRgb = (hex: string): [number, number, number] => {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex)
  return m ? [parseInt(m[1], 16) / 255, parseInt(m[2], 16) / 255, parseInt(m[3], 16) / 255] : [0, 0, 0]
}

/** The WebGL pipeline: shared passes (blur, contrast curve, final composite) around a pluggable style (see ./styles). */
export class ZyanRenderer implements Gfx {
  // `Gfx` members below are public for the styles' benefit
  readonly gl: WebGL2RenderingContext
  private progs: Record<'blur' | 'shape' | 'blit', Prog>
  readonly src: WebGLTexture
  a!: Target
  b!: Target
  w = 0
  h = 0
  private runtimes: Partial<Record<Style, StyleRuntime>> = {}
  private lastStyle: Style | null = null

  private canvas: HTMLCanvasElement

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas
    const gl = canvas.getContext('webgl2', { preserveDrawingBuffer: true })
    if (!gl) throw new Error('WebGL2 not supported')
    this.gl = gl
    // one full-screen quad shared by every program; program() wires it to each one's `pos` attribute
    const buf = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, buf)
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
    this.progs = { blur: this.program(BLUR), shape: this.program(SHAPE), blit: this.program(BLIT) }
    this.src = this.texture()
  }

  private compile(type: number, srcText: string) {
    const gl = this.gl
    const s = gl.createShader(type)!
    gl.shaderSource(s, srcText)
    gl.compileShader(s)
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? 'shader error')
    return s
  }

  program(frag: string): Prog {
    const gl = this.gl
    const p = gl.createProgram()!
    gl.attachShader(p, this.compile(gl.VERTEX_SHADER, VERT))
    gl.attachShader(p, this.compile(gl.FRAGMENT_SHADER, frag))
    gl.linkProgram(p)
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? 'link error')
    const u: Prog['u'] = new Proxy({} as Prog['u'], {
      get: (t, k: string) => (k in t ? t[k] : (t[k] = gl.getUniformLocation(p, k))),
    })
    const loc = gl.getAttribLocation(p, 'pos')
    gl.enableVertexAttribArray(loc)
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0)
    return { p, u }
  }

  private texture() {
    const gl = this.gl
    const t = gl.createTexture()!
    gl.bindTexture(gl.TEXTURE_2D, t)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    return t
  }

  target(): Target {
    const gl = this.gl
    const tex = this.texture()
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, this.w, this.h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)
    const fbo = gl.createFramebuffer()!
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0)
    return { tex, fbo }
  }

  resize(w: number, h: number) {
    if (w === this.w && h === this.h) return
    this.w = this.canvas.width = w
    this.h = this.canvas.height = h
    this.a = this.target()
    this.b = this.target()
    for (const rt of Object.values(this.runtimes)) rt.resize()
  }

  /** The style's runtime, created on first use. */
  private runtime(id: Style): StyleRuntime {
    let rt = this.runtimes[id]
    if (!rt) {
      rt = styleDef(id).create(this)
      rt.resize()
      this.runtimes[id] = rt
    }
    return rt
  }

  pass(prog: Prog, out: Target | null, bind: Record<string, WebGLTexture>) {
    const gl = this.gl
    gl.bindFramebuffer(gl.FRAMEBUFFER, out?.fbo ?? null)
    gl.viewport(0, 0, this.w, this.h)
    gl.useProgram(prog.p)
    let unit = 0
    for (const [name, tex] of Object.entries(bind)) {
      gl.activeTexture(gl.TEXTURE0 + unit)
      gl.bindTexture(gl.TEXTURE_2D, tex)
      gl.uniform1i(prog.u[name], unit++)
    }
  }

  draw() {
    this.gl.drawArrays(this.gl.TRIANGLE_STRIP, 0, 4)
  }

  blur(inp: WebGLTexture, sigma: number, time: number, wobble: number) {
    const { blur } = this.progs
    const gl = this.gl
    const set = () => {
      gl.uniform1f(blur.u.sigma, sigma)
      gl.uniform1f(blur.u.time, time)
      gl.uniform1f(blur.u.wobble, wobble)
      gl.uniform1f(blur.u.wobbleFreq, 1)
    }
    this.pass(blur, this.a, { tex: inp })
    set()
    gl.uniform2f(blur.u.dir, 1 / this.w, 0)
    this.draw()
    this.pass(blur, this.b, { tex: this.a.tex })
    set()
    gl.uniform1f(blur.u.wobble, 0)
    gl.uniform2f(blur.u.dir, 0, 1 / this.h)
    this.draw()
  }

  shape(inp: WebGLTexture, out: Target, p: EffectParams, amount: number) {
    const { shape } = this.progs
    const gl = this.gl
    this.pass(shape, out, { tex: inp })
    gl.uniform1f(shape.u.threshold, p.threshold)
    gl.uniform1f(shape.u.softness, p.softness)
    gl.uniform1f(shape.u.hardness, p.hardness)
    gl.uniform1f(shape.u.contrast, p.contrast)
    gl.uniform1f(shape.u.midpoint, p.midpoint)
    gl.uniform1f(shape.u.gamma, p.gamma)
    gl.uniform1f(shape.u.saturation, p.saturation)
    gl.uniform1f(shape.u.hueShift, p.hueShift)
    gl.uniform1f(shape.u.colorKeep, p.colorKeep)
    gl.uniform1f(shape.u.amount, amount)
    this.draw()
  }

  /** Longest allowed output width; frames wider than this are downscaled (preview only). */
  maxWidth = 1280

  /** Render a video element. `split` is 0 for full effect, else fraction (0..1) shown as original on the left. */
  render(video: HTMLVideoElement, p: EffectParams, time: number, split = 0) {
    const vw = video.videoWidth
    const vh = video.videoHeight
    if (!vw || !vh) return
    const scale = Math.min(1, this.maxWidth / vw)
    this.drawFrame(Math.round((vw * scale) / 2) * 2, Math.round((vh * scale) / 2) * 2, () => {
      this.gl.texImage2D(this.gl.TEXTURE_2D, 0, this.gl.RGBA, this.gl.RGBA, this.gl.UNSIGNED_BYTE, video)
    }, p, time, video.currentTime, split)
  }

  /** Render a canvas or bitmap at the given size (used for the preset thumbnails). */
  renderSource(source: TexImageSource, w: number, h: number, p: EffectParams, time: number, mediaTime = time) {
    this.drawFrame(w, h, () => {
      this.gl.texImage2D(this.gl.TEXTURE_2D, 0, this.gl.RGBA, this.gl.RGBA, this.gl.UNSIGNED_BYTE, source)
    }, p, time, mediaTime, 0)
  }

  /** Render raw RGBA pixels (top row first) at their native size. Used by the server-side export. */
  renderRaw(data: Uint8Array, w: number, h: number, p: EffectParams, time: number) {
    this.drawFrame(w, h, () => {
      this.gl.texImage2D(this.gl.TEXTURE_2D, 0, this.gl.RGBA, w, h, 0, this.gl.RGBA, this.gl.UNSIGNED_BYTE, data)
    }, p, time, time, 0)
  }

  /** Read the canvas back as RGBA, bottom row first (GL order). */
  readPixels(out: Uint8Array) {
    const gl = this.gl
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    gl.readPixels(0, 0, this.w, this.h, gl.RGBA, gl.UNSIGNED_BYTE, out)
  }

  private drawFrame(w: number, h: number, upload: () => void, p: EffectParams, time: number, mediaTime: number, split: number) {
    const gl = this.gl
    this.resize(w, h)

    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true)
    gl.bindTexture(gl.TEXTURE_2D, this.src)
    upload()

    if (p.style !== this.lastStyle) this.resetHistory()
    this.lastStyle = p.style
    const finalTex = this.runtime(p.style).render(p, time, mediaTime)

    const { blit } = this.progs
    this.pass(blit, null, { tex: finalTex, orig: this.src })
    gl.uniform1f(blit.u.split, split)
    gl.uniform1f(blit.u.grain, p.grain)
    gl.uniform1f(blit.u.grainSize, p.grainSize)
    gl.uniform1f(blit.u.time, time)
    gl.uniform1f(blit.u.duotone, p.duotone)
    gl.uniform3f(blit.u.duoDark, ...hexToRgb(p.duoDark))
    gl.uniform3f(blit.u.duoLight, ...hexToRgb(p.duoLight))
    // no explicit midtone = straight blend of the two ends
    const dk = hexToRgb(p.duoDark)
    const lt = hexToRgb(p.duoLight)
    const mid = p.duoMid ? hexToRgb(p.duoMid) : ([0, 1, 2].map((i) => (dk[i] + lt[i]) / 2) as [number, number, number])
    gl.uniform3f(blit.u.duoMid, ...mid)
    gl.uniform2f(blit.u.res, this.w, this.h)
    this.draw()
  }

  /** Forget every style's accumulated frames (new video, seek, style change). */
  resetHistory() {
    for (const rt of Object.values(this.runtimes)) rt.reset()
  }
}
