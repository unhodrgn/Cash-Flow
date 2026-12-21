import i18n from 'i18next'
import { initReactI18next } from 'react-i18next'
import { safeGet, safeSet } from '@/lib/storage'
import en from './locales/en.json'
import ko from './locales/ko.json'
import vi from './locales/vi.json'
import zh from './locales/zh.json'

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

/** Switch language and remember the user's choice. */
export function changeLocale(locale: Locale) {
  safeSet(STORAGE_KEY, locale)
  return i18n.changeLanguage(locale)
}

i18n.on('languageChanged', (lng) => {
  document.documentElement.lang = lng
})

void i18n.use(initReactI18next).init({
  resources: {
    vi: { translation: vi },
    ko: { translation: ko },
    en: { translation: en },
    zh: { translation: zh },
  },
  lng: initialLocale(),
  fallbackLng: 'en',
  interpolation: { escapeValue: false },
})

export default i18n
