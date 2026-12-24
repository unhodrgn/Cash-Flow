import i18n from 'i18next'
import { initReactI18next } from 'react-i18next'
import { showLoading } from '@/lib/loading'
import { safeGet, safeSet } from '@/lib/storage'

export type Locale = 'vi' | 'ko' | 'en' | 'zh'

export const locales: Locale[] = ['vi', 'ko', 'en', 'zh']

const STORAGE_KEY = 'cashflow.lang'

const isLocale = (v: string | null): v is Locale => locales.includes(v as Locale)

export function initialLocale(): Locale {
  const stored = safeGet(STORAGE_KEY)
  if (isLocale(stored)) return stored
  for (const lang of navigator.languages ?? []) {
    const base = lang.toLowerCase().split('-')[0]
    if (isLocale(base)) return base
  }
  return 'en'
}

let wanted: string

/** The language on screen, or the one that is being downloaded to replace it. */
export const wantedLocale = () => wanted

const LOAD_TIMEOUT_MS = 8000

/** A download that never answers must fail, or the app stays blank. */
const timeout = () =>
  new Promise<never>((_, reject) => setTimeout(() => reject(new Error('language timed out')), LOAD_TIMEOUT_MS))

async function load(locale: Locale) {
  if (i18n.hasResourceBundle(locale, 'translation')) return
  const { default: texts } = await showLoading(() =>
    Promise.race([import(`./locales/${locale}.json`), timeout()]),
  )
  i18n.addResourceBundle(locale, 'translation', texts)
}

/** Switch language and remember the user's choice. If its texts cannot be loaded, the language stays. */
export async function changeLocale(locale: Locale) {
  safeSet(STORAGE_KEY, locale) // first: a failed download can reload the page (vite:preloadError)
  wanted = locale
  try {
    await load(locale)
  } catch {
    if (wanted === locale) wanted = i18n.language
    return
  }
  if (wanted === locale) await i18n.changeLanguage(locale)
}

/** Before the first render: the user's language, else any that loads. False if none does. */
export async function startLocale(): Promise<boolean> {
  for (const locale of new Set<Locale>([initialLocale(), 'en', ...locales])) {
    try {
      await load(locale)
      await i18n.changeLanguage(locale)
      return true
    } catch {
      // the next one
    }
  }
  return false
}

i18n.on('languageChanged', (lng) => {
  wanted = lng
  document.documentElement.lang = lng
})

void i18n.use(initReactI18next).init({
  resources: {}, // see load()
  fallbackLng: false, // a test checks that every language has every key
  interpolation: { escapeValue: false },
})

export default i18n
