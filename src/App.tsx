import { useCallback, useEffect, useRef, useState } from 'react'
import { ZyanRenderer } from './effect/renderer'
import { ZYAN_DEFAULTS, type EffectParams } from './effect/params'
import { PRESETS } from './effect/styles'
import { useT } from './i18n'
import { onVideoDrop, pickVideo, videoUrl, type SourceFile } from './native'
import { CompareOverlay } from './ui/CompareOverlay'
import { ControlsPanel } from './ui/ControlsPanel'
import { TransportBar } from './ui/TransportBar'
import './index.css'

const BAR_H = 68 // transport bar (56) + its margin (12)
const PAD = 24

export default function App() {
  const { t } = useT()
  const stageRef = useRef<HTMLElement>(null)
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const videoRef = useRef<HTMLVideoElement>(null)
  const rendererRef = useRef<ZyanRenderer | null>(null)
  const paramsRef = useRef<EffectParams>(ZYAN_DEFAULTS)
  const splitRef = useRef(0)
  const [params, setParams] = useState<EffectParams>(ZYAN_DEFAULTS)
  const [file, setFile] = useState<SourceFile | null>(null)
  const [compare, setCompare] = useState(false)
  const [split, setSplit] = useState(0.5)
  const [error, setError] = useState<string | null>(null)
  const [aspect, setAspect] = useState(16 / 9)
  const [stage, setStage] = useState({ w: 0, h: 0 })

  paramsRef.current = params
  splitRef.current = compare ? split : 0

  const frame = useCallback(() => {
    const v = videoRef.current
    const r = rendererRef.current
    if (v && r && v.readyState >= 2) r.render(v, paramsRef.current, performance.now() / 1000, splitRef.current)
  }, [])

  useEffect(() => {
    try {
      rendererRef.current = new ZyanRenderer(canvasRef.current!)
    } catch (e) {
      setError(String(e))
    }
  }, [])

  // render loop (also redraws while paused so sliders give live feedback)
  useEffect(() => {
    let raf = 0
    const loop = () => {
      frame()
      raf = requestAnimationFrame(loop)
    }
    raf = requestAnimationFrame(loop)
    return () => cancelAnimationFrame(raf)
  }, [frame])

  // Fit the preview into the stage so overlays can be positioned against its exact box.
  useEffect(() => {
    const el = stageRef.current!
    const measure = () => setStage({ w: el.clientWidth, h: el.clientHeight })
    measure()
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  const availW = Math.max(0, stage.w - PAD * 2)
  const availH = Math.max(0, stage.h - BAR_H - PAD * 2)
  const boxW = Math.min(availW, availH * aspect)
  const box = { width: Math.floor(boxW), height: Math.floor(boxW / aspect) }

  const src = file ? videoUrl(file) : null

  const onFile = useCallback((f: SourceFile | null) => {
    if (!f) return
    setFile(f)
    rendererRef.current?.resetHistory()
  }, [])
  const pick = useCallback(() => void pickVideo().then(onFile).catch((e) => setError(String(e))), [onFile])

  // Dropped files arrive as native drag-drop events (they carry real paths, which the export needs).
  useEffect(() => {
    let stop = false
    let unlisten: (() => void) | undefined
    void onVideoDrop(onFile).then((u) => (stop ? u() : (unlisten = u)))
    return () => {
      stop = true
      unlisten?.()
    }
  }, [onFile])

  return (
    <div className="app">
      <div className="drag" data-tauri-drag-region />
      <main
        ref={stageRef}
        className={src ? "stage has-video" : "stage"}
      >
        <div className="drag" data-tauri-drag-region />
        <video
          ref={videoRef}
          src={src ?? undefined}
          crossOrigin="anonymous"
          loop
          muted
          playsInline
          autoPlay
          hidden
          onLoadedMetadata={(e) => {
            const v = e.currentTarget
            if (v.videoWidth && v.videoHeight) setAspect(v.videoWidth / v.videoHeight)
          }}
        />
        <div className={src ? 'viewport' : 'viewport hidden'} style={box}>
          <canvas ref={canvasRef} className="canvas" />
          {src && compare && <CompareOverlay split={split} onChange={setSplit} />}
        </div>
        {!src && (
          <div className="drop" role="button" tabIndex={0} onClick={pick} onKeyDown={(e) => (e.key === 'Enter' || e.key === ' ') && pick()}>
            <span>{t('app.drop')}</span>
          </div>
        )}
        {error && <p className="error">{error.includes('WebGL2 not supported') ? t('error.webgl') : error}</p>}
        {src && <TransportBar videoRef={videoRef} compare={compare} onCompare={setCompare} onPick={pick} />}
      </main>
      <ControlsPanel params={params} onChange={setParams} presets={PRESETS} file={file} videoRef={videoRef} />
    </div>
  )
}
