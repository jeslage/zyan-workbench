import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useT } from '../i18n'

interface Props { title: string; text: string }

/** Small ⓘ button. Hover or keyboard focus previews the description; click pins it (needed on touch). */
export function InfoPopover({ title, text }: Props) {
  const { t } = useT()
  const [pinned, setPinned] = useState(false)
  const [hover, setHover] = useState(false)
  const btn = useRef<HTMLButtonElement>(null)
  const open = pinned || hover

  useEffect(() => {
    if (!open) return
    const close = () => { setPinned(false); setHover(false) }
    const down = (e: PointerEvent) => !btn.current?.contains(e.target as Node) && close()
    const key = (e: KeyboardEvent) => e.key === 'Escape' && close()
    document.addEventListener('pointerdown', down)
    window.addEventListener('keydown', key)
    window.addEventListener('scroll', close, true)
    window.addEventListener('resize', close)
    return () => {
      document.removeEventListener('pointerdown', down)
      window.removeEventListener('keydown', key)
      window.removeEventListener('scroll', close, true)
      window.removeEventListener('resize', close)
    }
  }, [open])

  return (
    <>
      <button
        ref={btn}
        className={open ? 'info-btn on' : 'info-btn'}
        aria-label={t('info.about', { title })}
        aria-expanded={open}
        onClick={() => setPinned((p) => !p)}
        onMouseEnter={() => setHover(true)}
        onMouseLeave={() => setHover(false)}
        onFocus={(e) => e.currentTarget.matches(':focus-visible') && setHover(true)}
        onBlur={() => setHover(false)}
      >
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <circle cx="12" cy="12" r="9" /><path d="M12 11v5" /><path d="M12 7.6v.01" />
        </svg>
      </button>
      {open && createPortal(<Bubble anchor={btn.current!} title={title} text={text} />, document.body)}
    </>
  )
}

function Bubble({ anchor, title, text }: Props & { anchor: HTMLElement }) {
  const ref = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState({ top: -9999, left: -9999 })

  useLayoutEffect(() => {
    const a = anchor.getBoundingClientRect()
    const el = ref.current!
    const w = el.offsetWidth
    const h = el.offsetHeight
    const left = Math.min(Math.max(8, a.left + a.width / 2 - w / 2), window.innerWidth - w - 8)
    const below = a.bottom + 8
    setPos({ left, top: below + h > window.innerHeight - 8 ? Math.max(8, a.top - h - 8) : below })
  }, [anchor])

  return (
    <div ref={ref} className="info-pop" style={pos} role="tooltip">
      <div className="info-title">{title}</div>
      {text}
    </div>
  )
}
