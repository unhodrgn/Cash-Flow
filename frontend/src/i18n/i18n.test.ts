import { act, cleanup, render, screen } from '@testing-library/react'
import { createElement } from 'react'
import { afterEach, expect, it, vi } from 'vitest'
import { eventForms } from '@/features/ledger/eventForms'
import { cashRows } from '@/features/reports/cashRows'
import NotFoundPage from '@/pages/NotFoundPage'
import i18n, { changeLocale, initialLocale } from '.'
import en from './locales/en.json'
import ko from './locales/ko.json'
import viLocale from './locales/vi.json'
import zh from './locales/zh.json'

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

it('every error, account kind, default category, entry type, cash-flow row and balance group has a text in every language', () => {
  const wanted = {
    errors: ['name_in_use', 'idempotency_key_reused', 'entry_void', 'account_opening', 'has_refunds', 'balance_not_zero', 'archived', 'system_category', 'has_children', 'parent_archived'],
    fieldErrors: ['not_positive', 'zero', 'too_large', 'currency_mismatch', 'same_account', 'same_currency', 'wrong_kind', 'exceeds_total', 'before_opening', 'before_purchase', 'after_entries', 'after_refund', 'opening_exists', 'in_future', 'not_found', 'not_refundable', 'not_allowed', 'too_many', 'archived'],
    kinds: ['bank', 'cash', 'wallet', 'deposit', 'other_asset', 'credit_card', 'loan'],
    categories: ['rent', 'telecom', 'transport', 'education', 'living', 'food', 'coffee', 'household', 'entertainment', 'clothing', 'health_insurance', 'medical', 'fees_interest', 'uncategorised', 'salary', 'part_time', 'translation', 'interpreting', 'scholarship', 'other'],
    'entry.types': Object.keys(eventForms),
    'reports.rows': Object.keys(cashRows),
    'reports.groups': ['cash', 'receivables', 'deposits', 'other_assets', 'cards', 'loans', 'payables'],
    // These three have their label from another screen.
    'entry.fields': Object.values(eventForms).flat().map((f) => f.name).filter((n) => !['currency', 'direction', 'others'].includes(n)).concat('paid_by'),
  }
  const missing = Object.entries({ vi: viLocale, ko, en, zh }).flatMap(([locale, file]) => {
    const keys = new Set(flatten(file))
    return Object.entries(wanted).flatMap(([group, names]) =>
      names.filter((n) => !keys.has(`${group}.${n}`)).map((n) => `${locale}: missing ${group}.${n}`),
    )
  })
  expect(missing).toEqual([])
})

it('switching to ko shows Korean text', async () => {
  render(createElement(NotFoundPage))
  await act(() => i18n.changeLanguage('ko'))
  expect(screen.getByText('페이지를 찾을 수 없음')).toBeTruthy()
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
