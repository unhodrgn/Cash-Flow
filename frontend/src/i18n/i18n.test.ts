import { act, cleanup, render, screen } from '@testing-library/react'
import { createElement } from 'react'
import { afterEach, expect, it, vi } from 'vitest'
import HomePage from '@/pages/HomePage'
import i18n, { changeLocale, initialLocale } from '.'
import en from './locales/en.json'
import ko from './locales/ko.json'
import viLocale from './locales/vi.json'
import zh from './locales/zh.json'

// The tagline is what is under test; the health badge would make a real network call.
vi.mock('@/features/health/HealthBadge', () => ({ HealthBadge: () => null }))
// HomePage also reads the signed-in user, which needs a query client.
vi.mock('@/features/auth/useMe', () => ({ useMe: () => ({ data: null }) }))

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  localStorage.clear()
})

function flatten(obj: object, prefix = ''): string[] {
  return Object.entries(obj).flatMap(([k, v]) =>
    typeof v === 'object' && v !== null ? flatten(v, `${prefix}${k}.`) : [`${prefix}${k}`],
  )
}

it('locale files have identical keys', () => {
  const files = { vi: viLocale, ko, en, zh }
  const keys = Object.fromEntries(Object.entries(files).map(([l, f]) => [l, new Set(flatten(f))]))
  const all = new Set(Object.values(keys).flatMap((s) => [...s]))
  const missing = Object.entries(keys).flatMap(([locale, set]) =>
    [...all].filter((k) => !set.has(k)).map((k) => `${locale}: missing ${k}`),
  )
  expect(missing).toEqual([])
})

it('switching to ko shows Korean tagline', async () => {
  render(createElement(HomePage))
  await act(() => i18n.changeLanguage('ko'))
  expect(screen.getByText('몇 초 만에 기록하고, 돈의 흐름을 한눈에.')).toBeTruthy()
})

it('initial locale: stored choice, then browser languages, then en', () => {
  const languages = vi.spyOn(navigator, 'languages', 'get')

  localStorage.setItem('cashflow.lang', 'ko')
  languages.mockReturnValue(['vi-VN'])
  expect(initialLocale()).toBe('ko')

  localStorage.setItem('cashflow.lang', 'fr')
  languages.mockReturnValue(['fr-FR', 'zh-CN', 'vi'])
  expect(initialLocale()).toBe('zh')

  localStorage.clear()
  languages.mockReturnValue(['fr-FR', 'de'])
  expect(initialLocale()).toBe('en')
})

it('language still switches when localStorage throws', async () => {
  const boom = () => {
    throw new Error('storage blocked')
  }
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(boom)
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(boom)
  vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['ko-KR'])

  expect(initialLocale()).toBe('ko')
  await changeLocale('vi')
  expect(i18n.language).toBe('vi')
  expect(document.documentElement.lang).toBe('vi')
})
