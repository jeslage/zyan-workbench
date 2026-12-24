import { randomUUID } from 'node:crypto'
import { existsSync, readFileSync, renameSync, rmSync } from 'node:fs'
import type { AddressInfo } from 'node:net'
import { basename, extname, isAbsolute, join } from 'node:path'
import express from 'express'
import { ZYAN_DEFAULTS, type EffectParams } from '../src/effect/params.ts'
import { ffmpegPath, nextFrame, probe, startGlJob, type GlJob } from './gl-render.ts'

/** A hidden window rendering the export page. `done` resolves with an error message, or undefined when it ends cleanly. */
export interface PageHandle {
  done: Promise<string | undefined>
  close: () => void
}

export interface ServerOptions {
  /** The built frontend, served at `/` when present. */
  distDir: string
  /** The bundled `src/render-page.ts`, served to the export window. */
  renderPageJs: string
  /** Every /api request must carry this in `X-Zyan-Token`, so web pages in other browsers can't drive the local server. */
  token: string
  /** Fixed port, or 0 for any free one. */
  port?: number
  openPage: (url: string) => PageHandle
}

export interface ServerHandle {
  port: number
  /** Stops a running export (removing its partial file) and the HTTP server. */
  shutdown: () => void
}

/** What `GET /api/export` returns. */
interface ExportState {
  status: 'running' | 'done' | 'error'
  progress: number
  error?: string
  /** Source file name. */
  name: string
  outputPath: string
}

interface Job {
  id: string
  state: ExportState
  input: string
  /** Rendered here first, then renamed over `state.outputPath` on success. */
  part: string
  params: EffectParams
  finishing?: boolean
  cancelled?: boolean
  gl?: GlJob
  page?: PageHandle
}

export async function startServer(opts: ServerOptions): Promise<ServerHandle> {
  let port = 0
  // One export at a time: the previous result stays readable until it is dismissed or replaced.
  let job: Job | null = null

  function finish(j: Job, error?: string) {
    if (j.state.status !== 'running' || j.finishing) return
    j.finishing = true
    j.gl?.kill()
    j.page?.close()
    if (!error) {
      try {
        renameSync(j.part, j.state.outputPath)
        j.state.progress = 1
      } catch (e) {
        error = `Could not write ${j.state.outputPath}: ${e instanceof Error ? e.message : e}`
      }
    }
    if (error) rmSync(j.part, { force: true })
    j.state.error = error
    j.state.status = error ? 'error' : 'done'
    if (j.cancelled && job === j) job = null
  }

  /** Decode with ffmpeg, run the preview's own WebGL renderer in a hidden window, encode with ffmpeg. */
  async function runGl(j: Job, height: number, fpsReq: number) {
    const info = await probe(j.input, height)
    const fps = fpsReq || Math.round(info.fps * 1000) / 1000
    j.gl = startGlJob({
      input: j.input, output: j.part, params: j.params, width: info.width, height: info.height, fps, duration: info.duration,
      onFinish: (err) => finish(j, err),
    })
    j.page = opts.openPage(`http://127.0.0.1:${port}/api/render-page?job=${j.id}`)
    const err = await j.page.done
    if (err) finish(j, err)
  }

  const app = express()
  app.use('/api', (req, res, next) => (req.get('x-zyan-token') === opts.token ? next() : void res.sendStatus(403)))

  app.post('/api/render', express.json({ limit: '1mb' }), (req, res) => {
    if (!ffmpegPath) return void res.status(500).json({ error: 'ffmpeg binary not found' })
    if (job?.state.status === 'running') return void res.status(409).json({ error: 'An export is already running' })
    const { inputPath, outputPath } = req.body ?? {}
    if (typeof inputPath !== 'string' || !isAbsolute(inputPath) || !existsSync(inputPath)) return void res.status(400).json({ error: 'input file not found' })
    if (typeof outputPath !== 'string' || !isAbsolute(outputPath) || extname(outputPath).toLowerCase() !== '.mp4') {
      return void res.status(400).json({ error: 'output must be an absolute .mp4 path' })
    }
    const params: EffectParams = { ...ZYAN_DEFAULTS, ...(typeof req.body.params === 'object' ? req.body.params : {}) }
    const height = Math.min(2160, Math.max(240, Math.round((Number(req.body.height) || 1080) / 2) * 2))
    const fps = Number(req.body.fps) || 0

    const j: Job = {
      id: randomUUID(), input: inputPath, part: `${outputPath}.part`, params,
      state: { status: 'running', progress: 0, name: basename(inputPath), outputPath },
    }
    job = j
    runGl(j, height, fps).catch((e) => finish(j, String(e?.message ?? e)))
    res.json(j.state)
  })

  app.get('/api/export', (_req, res) => void res.json(job?.state ?? { status: 'idle' }))

  /** Cancels a running export, or dismisses a finished one. */
  app.delete('/api/export', (_req, res) => {
    if (job?.state.status === 'running') {
      job.cancelled = true
      finish(job, 'Cancelled')
    }
    job = null
    res.sendStatus(204)
  })

  // --- export window plumbing --------------------------------------------------------------
  const glFor = (id: string) => (job?.id === id ? job.gl : undefined)
  app.get('/api/render-page', (_req, res) => {
    res.type('html').send('<!doctype html><meta charset="utf-8"><body><script src="/api/render-page.js"></script>')
  })
  app.get('/api/render-page.js', (_req, res) => void res.type('js').send(readFileSync(opts.renderPageJs, 'utf8')))
  app.get('/api/jobs/:id/config', (req, res) => {
    const gl = glFor(req.params.id)
    if (!gl) return void res.sendStatus(404)
    res.json({ params: gl.params, width: gl.width, height: gl.height, fps: gl.fps })
  })
  app.get('/api/jobs/:id/frame', async (req, res) => {
    const gl = glFor(req.params.id)
    if (!gl) return void res.sendStatus(404)
    const frame = await nextFrame(gl)
    if (!frame) {
      gl.encoder.stdin!.end()
      return void res.sendStatus(204)
    }
    gl.framesIn++
    res.type('application/octet-stream').send(frame)
  })
  app.post('/api/jobs/:id/out', express.raw({ type: 'application/octet-stream', limit: '256mb' }), async (req, res) => {
    const gl = glFor(req.params.id)
    if (!job || !gl) return void res.sendStatus(404)
    if (!Buffer.isBuffer(req.body) || req.body.length !== gl.frameSize) return void res.sendStatus(400)
    const stdin = gl.encoder.stdin!
    if (!stdin.write(req.body)) await new Promise<void>((r) => stdin.once('drain', r))
    gl.framesOut++
    job.state.progress = Math.min(0.99, gl.framesOut / gl.totalFrames)
    res.sendStatus(200)
  })

  if (existsSync(join(opts.distDir, 'index.html'))) app.use(express.static(opts.distDir))

  return new Promise<ServerHandle>((resolve, reject) => {
    const server = app.listen(opts.port ?? 0, '127.0.0.1', () => {
      port = (server.address() as AddressInfo).port
      resolve({
        port,
        shutdown: () => {
          if (job?.state.status === 'running') {
            job.cancelled = true
            finish(job, 'Cancelled')
          }
          server.close()
        },
      })
    })
    server.on('error', reject)
  })
}
