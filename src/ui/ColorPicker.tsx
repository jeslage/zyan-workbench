import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from 'react'
import { createPortal } from 'react-dom'
import { useT } from '../i18n'

interface HSV { h: number; s: number; v: number } // h 0..360, s/v 0..1

const clamp = (n: number, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, n))

/** Accepts #rgb / #rrggbb with or without the hash; returns #rrggbb or null. */
export function normalizeHex(input: string): string | null {
  let h = input.trim().replace(/^#/, '')
  if (/^[0-9a-f]{3}$/i.test(h)) h = h.split('').map((c) => c + c).join('')
  return /^[0-9a-f]{6}$/i.test(h) ? `#${h.toLowerCase()}` : null
}

function hexToHsv(hex: string, fallbackHue = 0): HSV {
  const n = normalizeHex(hex) ?? '#000000'
  const r = parseInt(n.slice(1, 3), 16) / 255
  const g = parseInt(n.slice(3, 5), 16) / 255
  const b = parseInt(n.slice(5, 7), 16) / 255
  const max = Math.max(r, g, b)
  const d = max - Math.min(r, g, b)
  let h = fallbackHue // greys have no hue, keep the one the user was on
  if (d > 0) {
    if (max === r) h = ((g - b) / d + 6) % 6
    else if (max === g) h = (b - r) / d + 2
    else h = (r - g) / d + 4
    h *= 60
  }
  return { h, s: max === 0 ? 0 : d / max, v: max }
}

function hsvToHex({ h, s, v }: HSV): string {
  const f = (n: number) => {
    const k = (n + h / 60) % 6
    return v - v * s * Math.max(0, Math.min(k, 4 - k, 1))
  }
  const to = (x: number) => Math.round(x * 255).toString(16).padStart(2, '0')
  return `#${to(f(5))}${to(f(3))}${to(f(1))}`
}

const PALETTE = ['#0a0a0a', '#ffffff', '#7b8cff', '#ff5fd2', '#ffd23f', '#3ddc97', '#ff6b35', '#1a0033']
const RECENT_KEY = 'zyan.recentColors.v1'

const loadRecent = (): string[] => {
  try {
    const raw = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]')
    return Array.isArray(raw) ? raw.filter((c) => typeof c === 'string' && normalizeHex(c)).slice(0, 8) : []
  } catch {
    return []
  }
}
const saveRecent = (list: string[]) => {
  try { localStorage.setItem(RECENT_KEY, JSON.stringify(list)) } catch { /* storage unavailable */ }
}

type EyeDropperCtor = new () => { open: () => Promise<{ sRGBHex: string }> }
const EyeDropper = (window as unknown as { EyeDropper?: EyeDropperCtor }).EyeDropper

interface Props {
  value: string
  onChange: (hex: string) => void
  label: string
  /** Shown as an automatic value; offers a button to go back to it after a manual pick. */
  auto?: boolean
  onReset?: () => void
}

export function ColorPicker({ value, onChange, label, auto, onReset }: Props) {
  const { t } = useT()
  const [open, setOpen] = useState(false)
  const btn = useRef<HTMLButtonElement>(null)
  return (
    <>
      <button ref={btn} className="swatch-btn" onClick={() => setOpen((o) => !o)} aria-haspopup="dialog" aria-expanded={open} title={t('cp.colour', { label })}>
        <span className={auto ? 'swatch auto' : 'swatch'} style={{ background: value }} />
        <span>{label}{auto ? ` · ${t('duo.auto')}` : ''}</span>
      </button>
      {open && createPortal(<Popover anchor={btn.current!} value={value} label={label} onChange={onChange} auto={auto} onReset={onReset} onClose={() => setOpen(false)} />, document.body)}
    </>
  )
}

function Popover({ anchor, value, label, onChange, auto, onReset, onClose }: Props & { anchor: HTMLElement; onClose: () => void }) {
  const { t } = useT()
  const ref = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState({ top: -9999, left: -9999 })
  const [hsv, setHsv] = useState<HSV>(() => hexToHsv(value))
  const [draft, setDraft] = useState<string | null>(null)
  const [recent, setRecent] = useState<string[]>(loadRecent)

  // follow external changes (e.g. the swap button) without disturbing our own edits
  useEffect(() => {
    if (hsvToHex(hsv) !== value) setHsv((cur) => hexToHsv(value, cur.h))
  }, [value]) // eslint-disable-line react-hooks/exhaustive-deps

  useLayoutEffect(() => {
    const a = anchor.getBoundingClientRect()
    const el = ref.current!
    const w = el.offsetWidth
    const h = el.offsetHeight
    const left = clamp(a.left, 8, window.innerWidth - w - 8)
    const below = a.bottom + 8
    setPos({ left, top: below + h > window.innerHeight - 8 ? Math.max(8, a.top - h - 8) : below })
  }, [anchor])

  useEffect(() => {
    const down = (e: globalThis.PointerEvent) => {
      const t = e.target as Node
      if (!ref.current?.contains(t) && !anchor.contains(t)) onClose()
    }
    const key = (e: KeyboardEvent) => e.key === 'Escape' && onClose()
    const scroll = (e: Event) => !ref.current?.contains(e.target as Node) && onClose()
    document.addEventListener('pointerdown', down)
    window.addEventListener('keydown', key)
    window.addEventListener('scroll', scroll, true)
    window.addEventListener('resize', onClose)
    return () => {
      document.removeEventListener('pointerdown', down)
      window.removeEventListener('keydown', key)
      window.removeEventListener('scroll', scroll, true)
      window.removeEventListener('resize', onClose)
    }
  }, [anchor, onClose])

  const set = (next: HSV) => {
    setHsv(next)
    setDraft(null)
    onChange(hsvToHex(next))
  }
  const remember = (hex: string) => {
    const list = [hex, ...recent.filter((c) => c !== hex)].slice(0, 8)
    setRecent(list)
    saveRecent(list)
  }
  const pick = (hex: string) => {
    const n = normalizeHex(hex)
    if (!n) return
    setHsv((cur) => hexToHsv(n, cur.h))
    setDraft(null)
    onChange(n)
    remember(n)
  }

  const svDrag = (e: PointerEvent<HTMLDivElement>) => {
    if (e.type === 'pointerdown') e.currentTarget.setPointerCapture(e.pointerId)
    else if (e.buttons !== 1) return
    const r = e.currentTarget.getBoundingClientRect()
    set({ h: hsv.h, s: clamp((e.clientX - r.left) / r.width), v: 1 - clamp((e.clientY - r.top) / r.height) })
  }
  const hueDrag = (e: PointerEvent<HTMLDivElement>) => {
    if (e.type === 'pointerdown') e.currentTarget.setPointerCapture(e.pointerId)
    else if (e.buttons !== 1) return
    const r = e.currentTarget.getBoundingClientRect()
    set({ ...hsv, h: clamp((e.clientX - r.left) / r.width) * 360 })
  }
  const commit = () => remember(value)

  const commitHex = () => {
    if (draft !== null) {
      const n = normalizeHex(draft)
      if (n) pick(n)
      setDraft(null)
    }
  }

  return (
    <div ref={ref} className="cp-pop" style={pos} role="dialog" aria-label={t('cp.colour', { label })}>
      <div
        className="cp-sv"
        style={{ backgroundColor: `hsl(${hsv.h} 100% 50%)` }}
        onPointerDown={svDrag}
        onPointerMove={svDrag}
        onPointerUp={commit}
      >
        <div className="cp-handle" style={{ left: `${hsv.s * 100}%`, top: `${(1 - hsv.v) * 100}%`, background: value }} />
      </div>
      <div className="cp-hue" onPointerDown={hueDrag} onPointerMove={hueDrag} onPointerUp={commit}>
        <div className="cp-handle hue" style={{ left: `${(hsv.h / 360) * 100}%`, background: `hsl(${hsv.h} 100% 50%)` }} />
      </div>
      <div className="cp-row">
        <span className="cp-preview" style={{ background: value }} />
        <input
          className="cp-hex"
          value={draft ?? value.toUpperCase()}
          onChange={(e) => {
            setDraft(e.target.value)
            const n = normalizeHex(e.target.value)
            if (n) { setHsv((cur) => hexToHsv(n, cur.h)); onChange(n) }
          }}
          onFocus={(e) => e.target.select()}
          onBlur={commitHex}
          onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
          spellCheck={false}
          aria-label={t('cp.hex')}
        />
        {EyeDropper && (
          <button
            className="icon"
            title={t('cp.eyedropper')}
            aria-label={t('cp.eyedropper')}
            onClick={() => new EyeDropper().open().then((r) => pick(r.sRGBHex), () => {})}
          >
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <path d="m14 7 3 3" /><path d="M19.5 4.5a2.1 2.1 0 0 1 0 3L16 11l-3-3 3.5-3.5a2.1 2.1 0 0 1 3 0z" /><path d="m13 8-8 8v3h3l8-8" />
            </svg>
          </button>
        )}
      </div>
      <div className="cp-swatches" aria-label={t('cp.palette')}>
        {PALETTE.map((c) => (
          <button key={c} className={c === value ? 'on' : ''} style={{ background: c }} title={c} aria-label={c} onClick={() => pick(c)} />
        ))}
      </div>
      {onReset && !auto && (
        <button className="cp-auto" onClick={() => { onReset(); onClose() }}>{t('cp.reset')}</button>
      )}
      {recent.length > 0 && (
        <>
          <div className="cp-label">{t('cp.recent')}</div>
          <div className="cp-swatches" aria-label={t('cp.recentAria')}>
            {recent.map((c) => (
              <button key={c} className={c === value ? 'on' : ''} style={{ background: c }} title={c} aria-label={c} onClick={() => pick(c)} />
            ))}
          </div>
        </>
      )}
    </div>
  )
}
