import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from 'react'
import { safeGet, safeSet } from '@/lib/storage'

export type Theme = 'light' | 'dark' | 'system'

const STORAGE_KEY = 'cashflow.theme'

const ThemeContext = createContext<{ theme: Theme; setTheme(t: Theme): void } | null>(null)

function storedTheme(): Theme {
  const v = safeGet(STORAGE_KEY)
  return v === 'light' || v === 'dark' || v === 'system' ? v : 'system'
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [theme, setThemeState] = useState<Theme>(storedTheme)

  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    const apply = () =>
      document.documentElement.classList.toggle(
        'dark',
        theme === 'dark' || (theme === 'system' && media.matches),
      )
    apply()
    if (theme !== 'system') return
    media.addEventListener('change', apply)
    return () => media.removeEventListener('change', apply)
  }, [theme])

  const setTheme = useCallback((t: Theme) => {
    safeSet(STORAGE_KEY, t)
    setThemeState(t)
  }, [])

  return <ThemeContext value={{ theme, setTheme }}>{children}</ThemeContext>
}

export function useTheme() {
  const ctx = useContext(ThemeContext)
  if (!ctx) throw new Error('useTheme must be used inside ThemeProvider')
  return ctx
}
