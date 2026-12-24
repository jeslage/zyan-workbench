import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import express from 'express'
import multer from 'multer'
import type { Page } from 'puppeteer-core'
import { ZYAN_DEFAULTS, type EffectParams } from '../src/effect/params.ts'
import { chromePath } from './chrome.ts'
import { buildFilterGraph } from './filtergraph.ts'
import { ffmpegPath, getPageBundle, nextFrame, openPage, probe, startGlJob, type GlJob } from './gl-render.ts'

/** What gets persisted to `<export dir>/meta.json` and returned by `GET /api/exports`. */
interface Meta {
  id: string
  name: string
  createdAt: number
  status: 'queued' | 'running' | 'done' | 'error'
  progress: number
  error?: string
  engine: 'webgl' | 'ffmpeg-filters'
  style: EffectParams['style']
  height: number
  fps: number // 0 = same as source
  size: number // bytes, once done
  thumb: boolean
}

type Job = {
  meta: Meta
  dir: string
  input: string
  output: string
  params: EffectParams
  finishing?: boolean
  deleted?: boolean
  /** Begins rendering; called by pump() once no other export is running. */
  start?: () => void
  gl?: GlJob
  page?: Page
}

const port = Number(process.env.PORT) || 8787
const exportRoot = process.env.EXPORT_DIR ?? join(process.cwd(), 'data', 'exports')
mkdirSync(exportRoot, { recursive: true })
const jobs = new Map<string, Job>()

// Exports run strictly one at a time (software WebGL + ffmpeg saturate a small VPS); the rest wait in `queue`.
let active: Job | null = null
let queue: Job[] = []

function pump() {
  if (active) return
  const next = queue.shift()
  if (!next) return
  active = next
  next.meta.status = 'running'
  saveMeta(next)
  next.start?.()
}

const saveMeta = (job: Job) => writeFileSync(join(job.dir, 'meta.json'), JSON.stringify(job.meta))

/** Reload past exports from disk. Anything still "running" belonged to a previous server process. */
function loadExports() {
  for (const id of readdirSync(exportRoot)) {
    const dir = join(exportRoot, id)
    try {
      const meta = { style: 'blob', ...JSON.parse(readFileSync(join(dir, 'meta.json'), 'utf8')) } as Meta
      const job: Job = { meta, dir, input: join(dir, 'input'), output: join(dir, 'output.mp4'), params: ZYAN_DEFAULTS }
      if (meta.status === 'running' || meta.status === 'queued') Object.assign(meta, { status: 'error', error: 'Interrupted by a server restart' })
      if (meta.status === 'done' && !existsSync(job.output)) continue
      rmSync(job.input, { force: true })
      saveMeta(job)
      jobs.set(meta.id, job)
    } catch {
      /* not an export folder */
    }
  }
}
loadExports()

const upload = multer({
  storage: multer.diskStorage({
    destination: (req, _file, cb) => {
      const dir = join(exportRoot, (req as express.Request & { jobId: string }).jobId)
      mkdirSync(dir, { recursive: true })
      cb(null, dir)
    },
    filename: (_req, _file, cb) => cb(null, 'input'),
  }),
})

function makeThumb(job: Job): Promise<boolean> {
  return new Promise((resolve) => {
    const out = join(job.dir, 'thumb.jpg')
    const ff = spawn(ffmpegPath!, ['-y', '-v', 'error', '-ss', '0.5', '-i', job.output, '-frames:v', '1', '-vf', 'scale=320:-2', out])
    ff.on('close', () => resolve(existsSync(out)))
  })
}

async function finish(job: Job, error?: string) {
  if (job.meta.status !== 'running' || job.finishing || job.deleted) return
  job.finishing = true
  job.gl?.kill()
  void job.page?.close().catch(() => {})
  if (!error) {
    job.meta.thumb = await makeThumb(job)
    job.meta.size = statSync(job.output).size
    job.meta.progress = 1
  } else {
    rmSync(job.output, { force: true })
  }
  rmSync(job.input, { force: true }) // the source upload is no longer needed
  job.meta.error = error
  job.meta.status = error ? 'error' : 'done'
  if (!job.deleted) saveMeta(job)
  if (active === job) {
    active = null
    pump()
  }
}

/** Exact-parity export: decode with ffmpeg, run the preview's own WebGL renderer in headless Chrome, encode with ffmpeg. */
async function runGl(job: Job, height: number, fpsReq: number) {
  const info = await probe(job.input, height)
  const fps = fpsReq || Math.round(info.fps * 1000) / 1000
  job.meta.height = info.height
  job.meta.fps = fpsReq
  job.gl = startGlJob({
    input: job.input, output: job.output, params: job.params, width: info.width, height: info.height, fps, duration: info.duration,
    onFinish: (err) => void finish(job, err),
  })
  const page = await openPage(job.meta.id, port)
  job.page = page
  page.on('pageerror', (e) => void finish(job, String(e)))
  await page.waitForFunction('window.__zyan.done || window.__zyan.error', { timeout: 0 }).catch(() => {})
  const err = (await page.evaluate('window.__zyan.error').catch(() => undefined)) as string | undefined
  if (err) void finish(job, err)
}

/** Fallback when Chrome is unavailable: approximate the look with an ffmpeg filter chain. */
function runFilters(job: Job, height: number, fps: number) {
  const filters = buildFilterGraph(job.params, height) + (fps ? `,fps=${fps}` : '')
  const ff = spawn(ffmpegPath!, [
    '-y', '-i', job.input, '-vf', filters, '-map', '0:v:0', '-map', '0:a:0?',
    '-c:v', 'libx264', '-preset', 'medium', '-crf', '18', '-pix_fmt', 'yuv420p',
    '-c:a', 'aac', '-b:a', '160k', '-movflags', '+faststart', '-progress', 'pipe:1', '-nostats', job.output,
  ])
  let duration = 0
  let log = ''
  ff.stderr.on('data', (d: Buffer) => {
    log = (log + d).slice(-4000)
    const m = /Duration: (\d+):(\d+):(\d+\.\d+)/.exec(log)
    if (m && !duration) duration = +m[1] * 3600 + +m[2] * 60 + +m[3]
  })
  ff.stdout.on('data', (d: Buffer) => {
    const last = [...d.toString().matchAll(/out_time_us=(\d+)/g)].at(-1)
    if (last && duration) job.meta.progress = Math.min(0.99, +last[1] / 1e6 / duration)
  })
  ff.on('close', (code) => void finish(job, code === 0 ? undefined : log.split('\n').slice(-6).join('\n')))
}

const app = express()

app.get('/api/health', (_req, res) => void res.json({ ok: true, engine: chromePath() ? 'webgl' : 'ffmpeg-filters' }))

app.post(
  '/api/render',
  (req, _res, next) => {
    ;(req as express.Request & { jobId: string }).jobId = randomUUID()
    next()
  },
  upload.single('video'),
  (req, res) => {
    if (!ffmpegPath) return void res.status(500).json({ error: 'ffmpeg binary not found' })
    if (!req.file) return void res.status(400).json({ error: 'missing video' })
    const id = (req as express.Request & { jobId: string }).jobId
    const dir = req.file.destination
    let params: EffectParams
    try {
      params = { ...ZYAN_DEFAULTS, ...JSON.parse(req.body.params ?? '{}') }
    } catch {
      rmSync(dir, { recursive: true, force: true })
      return void res.status(400).json({ error: 'invalid params' })
    }
    const height = Math.min(2160, Math.max(240, Math.round((Number(req.body.height) || 1080) / 2) * 2))
    const fps = Number(req.body.fps) || 0

    const engine = chromePath() ? 'webgl' : 'ffmpeg-filters'
    if (engine === 'ffmpeg-filters' && (params.style !== 'blob' || params.duotone > 0)) {
      rmSync(dir, { recursive: true, force: true })
      const what = params.style !== 'blob' ? `The “${params.style}” style` : 'Duotone'
      return void res.status(400).json({ error: `${what} needs Chrome for export (set CHROME_PATH)` })
    }
    const job: Job = {
      dir, params, input: req.file.path, output: join(dir, 'output.mp4'),
      meta: {
        id, name: req.file.originalname || 'video', createdAt: Date.now(), status: 'queued', progress: 0,
        engine, style: params.style, height, fps, size: 0, thumb: false,
      },
    }
    jobs.set(id, job)
    saveMeta(job)
    job.start = () => {
      if (engine === 'webgl') runGl(job, height, fps).catch((e) => void finish(job, String(e?.message ?? e)))
      else runFilters(job, height, fps)
    }
    queue.push(job)
    pump()
    res.json({ ...job.meta, queuePosition: queue.indexOf(job) + 1 || undefined })
  },
)

// --- exports: list / download / thumbnail / delete -----------------------------------------
app.get('/api/exports', (_req, res) => {
  const list = [...jobs.values()].map((j) => ({ ...j.meta, queuePosition: queue.indexOf(j) + 1 || undefined }))
  res.json(list.sort((a, b) => b.createdAt - a.createdAt))
})

app.get('/api/exports/:id/download', (req, res) => {
  const job = jobs.get(req.params.id)
  if (!job || job.meta.status !== 'done') return void res.sendStatus(404)
  const base = job.meta.name.replace(/\.[^.]+$/, '').replace(/[^\w.-]+/g, '_') || 'video'
  res.download(job.output, `${base}-zyan.mp4`)
})

app.get('/api/exports/:id/thumb', (req, res) => {
  const job = jobs.get(req.params.id)
  if (!job || !job.meta.thumb) return void res.sendStatus(404)
  res.set('Cache-Control', 'private, max-age=31536000, immutable')
  res.sendFile(join(job.dir, 'thumb.jpg'))
})

app.delete('/api/exports/:id', (req, res) => {
  const job = jobs.get(req.params.id)
  if (job) {
    job.deleted = true
    job.gl?.kill()
    void job.page?.close().catch(() => {})
    jobs.delete(req.params.id)
    queue = queue.filter((j) => j !== job)
    rmSync(job.dir, { recursive: true, force: true })
    if (active === job) {
      active = null
      pump()
    }
  }
  res.sendStatus(204)
})

// --- headless-Chrome plumbing --------------------------------------------------------------
app.get('/api/render-page', (_req, res) => {
  res.type('html').send('<!doctype html><meta charset="utf-8"><body><script src="/api/render-page.js"></script>')
})
app.get('/api/render-page.js', async (_req, res) => {
  res.type('js').send(await getPageBundle())
})
app.get('/api/jobs/:id/config', (req, res) => {
  const gl = jobs.get(req.params.id)?.gl
  if (!gl) return void res.sendStatus(404)
  res.json({ params: gl.params, width: gl.width, height: gl.height, fps: gl.fps })
})
app.get('/api/jobs/:id/frame', async (req, res) => {
  const gl = jobs.get(req.params.id)?.gl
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
  const job = jobs.get(req.params.id)
  const gl = job?.gl
  if (!job || !gl) return void res.sendStatus(404)
  if (!Buffer.isBuffer(req.body) || req.body.length !== gl.frameSize) return void res.sendStatus(400)
  const stdin = gl.encoder.stdin!
  if (!stdin.write(req.body)) await new Promise<void>((r) => stdin.once('drain', r))
  gl.framesOut++
  job.meta.progress = Math.min(0.99, gl.framesOut / gl.totalFrames)
  res.sendStatus(200)
})

// In production the built frontend (npm run build -> dist/) is served from the same process.
const dist = join(process.cwd(), 'dist')
if (existsSync(join(dist, 'index.html'))) app.use(express.static(dist))

app.listen(port, () => console.log(`zyan render server on :${port} (${chromePath() ? 'webgl export' : 'ffmpeg-filter export — Chrome not found'}), exports in ${exportRoot}`))
