import { spawn, type ChildProcess } from 'node:child_process'
import type { Readable } from 'node:stream'
import { build } from 'esbuild'
import ffmpegStatic from 'ffmpeg-static'
import type { EffectParams } from '../src/effect/params.ts'
import { getBrowser } from './chrome.ts'

// ffmpeg-static's CJS typings don't resolve under nodenext; the default export is the binary path.
export const ffmpegPath = ffmpegStatic as unknown as string | null

export interface GlJob {
  params: EffectParams
  width: number
  height: number
  fps: number
  frameSize: number
  decoder: ChildProcess
  encoder: ChildProcess
  frames: Readable
  framesIn: number
  framesOut: number
  totalFrames: number
  closed: boolean
  kill: () => void
}

let pageBundle: Promise<string> | null = null
export const getPageBundle = () =>
  (pageBundle ??= build({
    entryPoints: [new URL('../src/render-page.ts', import.meta.url).pathname],
    bundle: true,
    format: 'iife',
    write: false,
    target: 'chrome110',
  }).then((r) => r.outputFiles[0].text))

/** Probe output frame size, fps and duration with ffmpeg (it prints stream info then exits non-zero). */
export function probe(input: string, height: number): Promise<{ width: number; height: number; fps: number; duration: number }> {
  return new Promise((resolve, reject) => {
    const ff = spawn(ffmpegPath!, ['-i', input, '-vf', `scale=-2:${height}`, '-frames:v', '1', '-f', 'null', '-'])
    let log = ''
    ff.stderr.on('data', (d: Buffer) => (log += d))
    ff.on('close', () => {
      const dur = /Duration: (\d+):(\d+):(\d+\.\d+)/.exec(log)
      const fps = /, ([\d.]+) fps/.exec(log)
      // The last "Video: ..., WxH" line is the output stream.
      const dims = [...log.matchAll(/Video: [^\n]*?, (\d{2,5})x(\d{2,5})/g)].pop()
      if (!dims) return reject(new Error('Could not read video stream'))
      resolve({
        width: +dims[1],
        height: +dims[2],
        fps: fps ? +fps[1] : 30,
        duration: dur ? +dur[1] * 3600 + +dur[2] * 60 + +dur[3] : 0,
      })
    })
  })
}

export function startGlJob(opts: {
  input: string
  output: string
  params: EffectParams
  width: number
  height: number
  fps: number
  duration: number
  onFinish: (err?: string) => void
}): GlJob {
  const { width, height, fps } = opts
  const frameSize = width * height * 4
  const decoder = spawn(ffmpegPath!, [
    '-v', 'error', '-i', opts.input,
    '-vf', `scale=${width}:${height},fps=${fps}`,
    '-f', 'rawvideo', '-pix_fmt', 'rgba', '-',
  ])
  const encoder = spawn(ffmpegPath!, [
    '-y', '-v', 'error',
    '-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', `${width}x${height}`, '-framerate', String(fps), '-i', '-',
    '-i', opts.input,
    '-vf', 'vflip', // GL readPixels returns the bottom row first
    '-map', '0:v:0', '-map', '1:a:0?', '-shortest',
    '-c:v', 'libx264', '-preset', 'medium', '-crf', '18', '-pix_fmt', 'yuv420p',
    '-c:a', 'aac', '-b:a', '160k', '-movflags', '+faststart', opts.output,
  ])

  let errLog = ''
  for (const p of [decoder, encoder]) p.stderr!.on('data', (d: Buffer) => (errLog = (errLog + d).slice(-3000)))

  const job: GlJob = {
    params: opts.params, width, height, fps, frameSize, decoder, encoder,
    frames: decoder.stdout!, framesIn: 0, framesOut: 0,
    totalFrames: Math.max(1, Math.round(opts.duration * fps)),
    closed: false,
    kill: () => {
      job.closed = true
      decoder.kill('SIGKILL')
      encoder.kill('SIGKILL')
    },
  }

  encoder.on('close', (code) => {
    job.closed = true
    opts.onFinish(code === 0 ? undefined : errLog || `encoder exited with ${code}`)
  })
  encoder.stdin!.on('error', () => { /* surfaced via the encoder's exit */ })
  return job
}

/** Resolves with the next full frame from the decoder, or null once it is exhausted. */
export function nextFrame(job: GlJob): Promise<Buffer | null> {
  const s = job.frames
  return new Promise((resolve) => {
    const tryRead = () => {
      const chunk = s.read(job.frameSize) as Buffer | null
      if (chunk) return cleanup(), resolve(chunk)
      if (s.readableEnded || s.destroyed) return cleanup(), resolve(null)
    }
    const cleanup = () => {
      s.off('readable', tryRead)
      s.off('end', tryRead)
      s.off('close', tryRead)
    }
    s.on('readable', tryRead)
    s.on('end', tryRead)
    s.on('close', tryRead)
    tryRead()
  })
}

export async function openPage(id: string, port: number) {
  const browser = await getBrowser()
  const page = await browser.newPage()
  await page.goto(`http://localhost:${port}/api/render-page?job=${id}`)
  return page
}
