import type { EffectParams } from './params'
import { BLIT, BLUR, SHAPE, TEMPORAL, TRAIL, VERT } from './shaders'

const hexToRgb = (hex: string): [number, number, number] => {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex)
  return m ? [parseInt(m[1], 16) / 255, parseInt(m[2], 16) / 255, parseInt(m[3], 16) / 255] : [0, 0, 0]
}

interface Target { tex: WebGLTexture; fbo: WebGLFramebuffer }
type Prog = { p: WebGLProgram; u: Record<string, WebGLUniformLocation | null> }

export class ZyanRenderer {
  private gl: WebGL2RenderingContext
  private progs: Record<'blur' | 'shape' | 'temporal' | 'blit' | 'trail', Prog>
  private src: WebGLTexture
  private a!: Target
  private b!: Target
  private hist: [Target, Target] | null = null
  private histIdx = 0
  private w = 0
  private h = 0
  private haveHistory = false
  private trail: [Target, Target] | null = null
  private trailIdx = 0
  private lastTick = -1
  private lastStyle: EffectParams['style'] | null = null

  private canvas: HTMLCanvasElement

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas
    const gl = canvas.getContext('webgl2', { preserveDrawingBuffer: true })
    if (!gl) throw new Error('WebGL2 not supported')
    this.gl = gl
    this.progs = {
      blur: this.program(BLUR),
      shape: this.program(SHAPE),
      temporal: this.program(TEMPORAL),
      blit: this.program(BLIT),
      trail: this.program(TRAIL),
    }
    const buf = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, buf)
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
    for (const { p } of Object.values(this.progs)) {
      const loc = gl.getAttribLocation(p, 'pos')
      gl.enableVertexAttribArray(loc)
      gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0)
    }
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

  private program(frag: string): Prog {
    const gl = this.gl
    const p = gl.createProgram()!
    gl.attachShader(p, this.compile(gl.VERTEX_SHADER, VERT))
    gl.attachShader(p, this.compile(gl.FRAGMENT_SHADER, frag))
    gl.linkProgram(p)
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? 'link error')
    const u: Prog['u'] = new Proxy({} as Prog['u'], {
      get: (t, k: string) => (k in t ? t[k] : (t[k] = gl.getUniformLocation(p, k))),
    })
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

  private target(): Target {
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
    this.hist = [this.target(), this.target()]
    this.trail = [this.target(), this.target()]
    this.haveHistory = false
    this.lastTick = -1
  }

  private pass(prog: Prog, out: Target | null, bind: Record<string, WebGLTexture>) {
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

  private draw() {
    this.gl.drawArrays(this.gl.TRIANGLE_STRIP, 0, 4)
  }

  private blur(inp: WebGLTexture, sigma: number, p: EffectParams, time: number, wobble: number) {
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
    void p
  }

  private shape(inp: WebGLTexture, out: Target, p: EffectParams, amount: number) {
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
    const sigma = (p.blur / 100) * this.h
    const finalTex = p.style === 'trails' ? this.trailsLook(sigma, p, time, mediaTime) : this.blobLook(sigma, p, time)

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

  /** Blur -> blob threshold -> goo -> temporal smoothing. Returns the texture to composite. */
  private blobLook(sigma: number, p: EffectParams, time: number): WebGLTexture {
    const gl = this.gl
    // blur -> shape (result in `a`)
    this.blur(this.src, sigma, p, time, p.wobble)
    this.shape(this.b.tex, this.a, p, 1)
    let result = this.a
    if (p.goo > 0) {
      this.blur(this.a.tex, sigma * 0.6, p, time, 0)
      this.shape(this.b.tex, this.a, p, p.goo)
      result = this.a
    }

    // temporal smoothing
    const hist = this.hist!
    const prev = hist[this.histIdx]
    const next = hist[1 - this.histIdx]
    this.pass(this.progs.temporal, next, { cur: result.tex, prev: prev.tex })
    gl.uniform1f(this.progs.temporal.u.mixPrev, this.haveHistory ? p.temporal : 0)
    this.draw()
    this.histIdx = 1 - this.histIdx
    this.haveHistory = true
    return next.tex
  }

  /**
   * Low-frame-rate trails. A new source frame is folded into the trail buffer only when the media clock
   * crosses a `holdFps` boundary, so the look depends on media time, not on display refresh or export fps.
   * The blur / contrast / colour look is then applied live to the buffer.
   */
  private trailsLook(sigma: number, p: EffectParams, time: number, mediaTime: number): WebGLTexture {
    const gl = this.gl
    const trail = this.trail!
    const tick = Math.floor(mediaTime * p.holdFps + 1e-6)
    if (tick !== this.lastTick) {
      // seeking backwards or far forwards restarts the trail from the new frame
      const reset = this.lastTick < 0 || tick < this.lastTick || tick - this.lastTick > 8
      const { trail: prog } = this.progs
      const next = trail[1 - this.trailIdx]
      this.pass(prog, next, { cur: this.src, prev: trail[this.trailIdx].tex })
      gl.uniform1f(prog.u.decay, p.trailLength)
      gl.uniform1f(prog.u.mode, p.trailMode)
      gl.uniform1f(prog.u.zoom, p.trailZoom)
      gl.uniform1f(prog.u.smear, p.trailSmear)
      gl.uniform1f(prog.u.hueStep, p.trailHue)
      gl.uniform1f(prog.u.reset, reset ? 1 : 0)
      gl.uniform2f(prog.u.drift, p.trailDriftX * 0.02, p.trailDriftY * 0.02)
      gl.uniform2f(prog.u.texel, 1 / this.w, 1 / this.h)
      this.draw()
      this.trailIdx = 1 - this.trailIdx
      this.lastTick = tick
    }
    this.blur(trail[this.trailIdx].tex, sigma, p, time, 0)
    // hardness 0: contrast curve only, no blob mask
    this.shape(this.b.tex, this.a, { ...p, hardness: 0 }, 1)
    return this.a.tex
  }

  resetHistory() {
    this.haveHistory = false
    this.lastTick = -1
  }
}
