import { useRef, type KeyboardEvent, type PointerEvent } from 'react'
import { useT } from '../i18n'

interface Props {
  split: number
  onChange: (v: number) => void
}

const clamp = (v: number) => Math.min(0.99, Math.max(0.01, v))

/** Draggable before/after divider laid over the preview. Left of the line is the original. */
export function CompareOverlay({ split, onChange }: Props) {
  const { t } = useT()
  const ref = useRef<HTMLDivElement>(null)
  const dragging = useRef(false)

  const move = (e: PointerEvent) => {
    const r = ref.current!.getBoundingClientRect()
    onChange(clamp((e.clientX - r.left) / r.width))
  }
  const key = (e: KeyboardEvent) => {
    const step = e.shiftKey ? 0.1 : 0.02
    if (e.key === 'ArrowLeft') onChange(clamp(split - step))
    else if (e.key === 'ArrowRight') onChange(clamp(split + step))
    else return
    e.preventDefault()
  }

  return (
    <div
      ref={ref}
      className="compare"
      onPointerDown={(e) => {
        dragging.current = true
        e.currentTarget.setPointerCapture(e.pointerId)
        move(e)
      }}
      onPointerMove={(e) => dragging.current && move(e)}
      onPointerUp={() => (dragging.current = false)}
      onPointerCancel={() => (dragging.current = false)}
    >
      <span className="compare-tag left">{t('compare.before')}</span>
      <span className="compare-tag right">{t('compare.after')}</span>
      <div
        className="compare-line"
        style={{ left: `${split * 100}%` }}
        role="slider"
        tabIndex={0}
        aria-label={t('compare.position')}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(split * 100)}
        onKeyDown={key}
      >
        <div className="compare-knob">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <path d="m9 7-5 5 5 5" />
            <path d="m15 7 5 5-5 5" />
          </svg>
        </div>
      </div>
    </div>
  )
}
