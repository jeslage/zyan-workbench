import { useEffect, useState, type CSSProperties, type RefObject } from 'react'
import { useT } from '../i18n'

interface Props {
  videoRef: RefObject<HTMLVideoElement | null>
  compare: boolean
  onCompare: (on: boolean) => void
  onFile: (f: File | undefined) => void
}

const fmt = (t: number) => {
  if (!Number.isFinite(t) || t < 0) t = 0
  const m = Math.floor(t / 60)
  const s = Math.floor(t % 60)
  return `${m}:${s.toString().padStart(2, '0')}`
}

const I = { viewBox: '0 0 24 24', width: 18, height: 18, fill: 'none', stroke: 'currentColor', strokeWidth: 1.8, strokeLinecap: 'round', strokeLinejoin: 'round' } as const
const Play = () => <svg {...I} fill="currentColor"><path d="M8 5.5v13l11-6.5z" /></svg>
const Pause = () => <svg {...I} fill="currentColor"><rect x="6.5" y="5" width="4" height="14" rx="1" /><rect x="13.5" y="5" width="4" height="14" rx="1" /></svg>
const VolOn = () => <svg {...I}><path d="M4 9.5v5h4l5 4v-13l-5 4z" /><path d="M16.5 9a4 4 0 0 1 0 6" /><path d="M19 6.5a8 8 0 0 1 0 11" /></svg>
const VolOff = () => <svg {...I}><path d="M4 9.5v5h4l5 4v-13l-5 4z" /><path d="m17 9.5 4 5M21 9.5l-4 5" /></svg>
const Loop = () => <svg {...I}><path d="M17 3l3 3-3 3" /><path d="M4 11V9a3 3 0 0 1 3-3h13" /><path d="M7 21l-3-3 3-3" /><path d="M20 13v2a3 3 0 0 1-3 3H4" /></svg>
const Split = () => <svg {...I}><rect x="3.5" y="4.5" width="17" height="15" rx="2" /><path d="M12 4.5v15" /><path d="M7 12h2M15 12h2" /></svg>
const Upload = () => <svg {...I}><path d="M12 15V4" /><path d="m7 9 5-5 5 5" /><path d="M5 20h14" /></svg>

export function TransportBar({ videoRef, compare, onCompare, onFile }: Props) {
  const { t } = useT()
  const [time, setTime] = useState(0)
  const [duration, setDuration] = useState(0)
  const [playing, setPlaying] = useState(false)
  const [muted, setMuted] = useState(true)
  const [loop, setLoop] = useState(true)

  useEffect(() => {
    const v = videoRef.current
    if (!v) return
    const sync = () => {
      setDuration(v.duration || 0)
      setPlaying(!v.paused)
      setMuted(v.muted)
      setLoop(v.loop)
    }
    sync()
    const events = ['loadedmetadata', 'durationchange', 'play', 'pause', 'volumechange', 'emptied'] as const
    events.forEach((e) => v.addEventListener(e, sync))
    // Smooth time readout; React skips the render when the value is unchanged.
    let raf = 0
    const tick = () => {
      setTime(v.currentTime)
      raf = requestAnimationFrame(tick)
    }
    raf = requestAnimationFrame(tick)
    return () => {
      events.forEach((e) => v.removeEventListener(e, sync))
      cancelAnimationFrame(raf)
    }
  }, [videoRef])

  const toggle = () => {
    const v = videoRef.current
    if (v) void (v.paused ? v.play() : v.pause())
  }
  const seek = (t: number) => {
    const v = videoRef.current
    if (v) v.currentTime = t
  }

  // Space toggles playback, arrows nudge the playhead; ignored while typing or focused on a control.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null
      if (t && /^(INPUT|SELECT|TEXTAREA|BUTTON)$/.test(t.tagName)) return
      if (t?.isContentEditable || t?.getAttribute('role') === 'slider') return
      const v = videoRef.current
      if (!v) return
      if (e.key === ' ') toggle()
      else if (e.key === 'ArrowLeft') v.currentTime = Math.max(0, v.currentTime - (e.shiftKey ? 5 : 1))
      else if (e.key === 'ArrowRight') v.currentTime = Math.min(v.duration || 0, v.currentTime + (e.shiftKey ? 5 : 1))
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const pct = duration ? Math.min(100, (time / duration) * 100) : 0

  return (
    <div className="transport">
      <button className="tbtn" onClick={toggle} title={playing ? t('tr.pauseHint') : t('tr.playHint')} aria-label={playing ? t('tr.pause') : t('tr.play')}>
        {playing ? <Pause /> : <Play />}
      </button>
      <span className="time">{fmt(time)}</span>
      <input
        className="range seek"
        type="range"
        min={0}
        max={duration || 1}
        step="any"
        value={Math.min(time, duration || 1)}
        style={{ '--pct': `${pct}%` } as CSSProperties}
        onChange={(e) => seek(+e.target.value)}
        aria-label={t('tr.seek')}
        disabled={!duration}
      />
      <span className="time">{fmt(duration)}</span>
      <button className="tbtn" onClick={() => { const v = videoRef.current; if (v) v.muted = !v.muted }} title={muted ? t('tr.unmute') : t('tr.mute')} aria-label={muted ? t('tr.unmute') : t('tr.mute')}>
        {muted ? <VolOff /> : <VolOn />}
      </button>
      <button className={loop ? 'tbtn on' : 'tbtn'} onClick={() => { const v = videoRef.current; if (v) v.loop = !v.loop; setLoop(!loop) }} title={t('tr.loop')} aria-label={t('tr.loop')} aria-pressed={loop}>
        <Loop />
      </button>
      <button className={compare ? 'tbtn on' : 'tbtn'} onClick={() => onCompare(!compare)} title={t('tr.compare')} aria-label={t('tr.compare')} aria-pressed={compare}>
        <Split />
      </button>
      <label className="tbtn" title={t('tr.replace')} aria-label={t('tr.replace')}>
        <Upload />
        <input type="file" accept="video/*" hidden onChange={(e) => { onFile(e.target.files?.[0]); e.target.value = '' }} />
      </label>
    </div>
  )
}
