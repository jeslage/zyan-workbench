import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { de } from './de'
import { en } from './en'

export type Lang = 'en' | 'de'
export const LANGS: Lang[] = ['en', 'de']

const dicts: Record<Lang, Record<string, string>> = { en, de }
const STORAGE_KEY = 'zyan.lang'

function initialLang(): Lang {
  try {
    const saved = localStorage.getItem(STORAGE_KEY)
    if (saved === 'en' || saved === 'de') return saved
  } catch { /* storage unavailable */ }
  return navigator.language?.toLowerCase().startsWith('de') ? 'de' : 'en'
}

type Vars = Record<string, string | number>

interface I18n {
  lang: Lang
  setLang: (l: Lang) => void
  /** Looks up `key`, falling back to English and then to the key itself; `{name}` placeholders come from `vars`. */
  t: (key: string, vars?: Vars) => string
}

const Ctx = createContext<I18n | null>(null)

export function LangProvider({ children }: { children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(initialLang)

  useEffect(() => {
    document.documentElement.lang = lang
  }, [lang])

  const setLang = useCallback((l: Lang) => {
    setLangState(l)
    try { localStorage.setItem(STORAGE_KEY, l) } catch { /* storage unavailable */ }
  }, [])

  const value = useMemo<I18n>(
    () => ({
      lang,
      setLang,
      t: (key, vars) => {
        const s = dicts[lang][key] ?? dicts.en[key] ?? key
        return vars ? s.replace(/\{(\w+)\}/g, (_, k: string) => String(vars[k] ?? `{${k}}`)) : s
      },
    }),
    [lang, setLang],
  )
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}

export function useT(): I18n {
  const ctx = useContext(Ctx)
  if (!ctx) throw new Error('useT must be used inside <LangProvider>')
  return ctx
}
