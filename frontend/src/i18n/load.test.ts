import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import i18n, { changeLocale, locales, startLocale, wantedLocale } from '.'

// What a test makes of a language file: slow or missing.
const files: Record<string, () => Promise<void>> = {}

/** Holds a language file back until the returned function is called. */
function hold(locale: string) {
  let arrive = () => {}
  const arrived = new Promise<void>((resolve) => (arrive = resolve))
  files[locale] = () => arrived
  return arrive
}
const fail = () => Promise.reject(new TypeError('Failed to fetch dynamically imported module'))

beforeEach(async () => {
  vi.resetModules() // or a file that loaded once never loads again
  await i18n.changeLanguage('vi')
  for (const locale of locales) {
    vi.doMock(`./locales/${locale}.json`, async () => {
      await files[locale]?.()
      return { default: { app: { loading: `loading ${locale}` } } }
    })
    if (locale !== 'vi') i18n.removeResourceBundle(locale, 'translation')
  }
})
afterEach(() => {
  for (const locale of locales) delete files[locale]
  vi.restoreAllMocks()
  localStorage.clear()
})

it('switches only when the texts are there', async () => {
  const arrive = hold('ko')
  const changed = changeLocale('ko')
  await Promise.resolve()
  expect([i18n.language, wantedLocale()]).toEqual(['vi', 'ko'])
  arrive()
  await changed
  expect(i18n.t('app.loading')).toBe('loading ko')
})

it('keeps the language when the texts cannot load, and remembers the choice for the reload', async () => {
  files.ko = fail
  await changeLocale('ko')
  expect([i18n.language, wantedLocale()]).toEqual(['vi', 'vi'])
  expect(localStorage.getItem('cashflow.lang')).toBe('ko')
  delete files.ko
  await changeLocale('ko')
  expect(i18n.language).toBe('ko')
})

it('the last pick wins, also when an earlier one arrives later', async () => {
  const arrive = hold('ko')
  const slow = changeLocale('ko')
  await changeLocale('zh')
  arrive()
  await slow
  expect(i18n.language).toBe('zh')
})

it('starts in another language when the first cannot load', async () => {
  vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['ko'])
  files.ko = fail
  expect(await startLocale()).toBe(true)
  expect(i18n.t('app.loading')).toBe('loading en')
})

it('starts in another language when the first never answers', async () => {
  vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['ko'])
  hold('ko')
  vi.useFakeTimers({ toFake: ['setTimeout'] })
  const started = startLocale()
  await vi.advanceTimersByTimeAsync(8000)
  vi.useRealTimers()
  expect(await started).toBe(true)
  expect(i18n.t('app.loading')).toBe('loading en')
})

it('says when no language can load', async () => {
  i18n.removeResourceBundle('vi', 'translation')
  for (const locale of locales) files[locale] = fail
  expect(await startLocale()).toBe(false)
})
