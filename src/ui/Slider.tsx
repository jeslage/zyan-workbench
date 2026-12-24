import { useState, type CSSProperties } from 'react'
import { useT } from '../i18n'
import { InfoPopover } from './InfoPopover'

interface Props {
  label: string
  value: number
  min: number
  max: number
  step: number
  defaultValue: number
  info?: string
  onChange: (v: number) => void
}

const decimals = (step: number) => (step >= 1 ? 0 : Math.min(3, Math.ceil(-Math.log10(step))))

export function Slider({ label, value, min, max, step, defaultValue, info, onChange }: Props) {
  const { t } = useT()
  const [draft, setDraft] = useState<string | null>(null)
  const d = decimals(step)
  const pct = ((value - min) / (max - min)) * 100
  const changed = Math.abs(value - defaultValue) > step / 2
  const commit = () => {
    if (draft !== null) {
      const n = parseFloat(draft)
      if (!Number.isNaN(n)) onChange(Math.min(max, Math.max(min, n)))
      setDraft(null)
    }
  }
  return (
    <div className="slider">
      <div className="slider-head">
        <span className="label-wrap">
          <span className="slider-label" onDoubleClick={() => onChange(defaultValue)} title={t('slider.dblclick')}>
            {label}
          </span>
          {info && <InfoPopover title={label} text={info} />}
        </span>
        {changed && (
          <button className="reset" onClick={() => onChange(defaultValue)} title={t('slider.reset')} aria-label={t('slider.resetAria', { label })}>
            ↺
          </button>
        )}
        <input
          className="num"
          value={draft ?? value.toFixed(d)}
          onChange={(e) => setDraft(e.target.value)}
          onFocus={(e) => e.target.select()}
          onBlur={commit}
          onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
          inputMode="decimal"
        />
      </div>
      <input
        className="range"
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        style={{ '--pct': `${pct}%` } as CSSProperties}
        onChange={(e) => onChange(+e.target.value)}
        onDoubleClick={() => onChange(defaultValue)}
      />
    </div>
  )
}
