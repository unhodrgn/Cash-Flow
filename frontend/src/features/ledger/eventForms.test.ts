import { account, entry, me } from '@/test/app'
import { expect, it } from 'vitest'
import type { components } from '@/lib/api/schema'
import { defaults, eventForms, myPart, suggestCategory, toDraft, toRequest } from './eventForms'

type Event = NonNullable<components['schemas']['EntryView']['event']>

const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })
const usd = (amount_minor: number) => ({ amount_minor, currency: 'USD' })

const accounts = [
  account(),
  account({ id: 'a2', name: 'Cash', kind: 'cash' }),
  account({ id: 'card', name: 'Shinhan card', kind: 'credit_card', is_cash: false }),
  account({ id: 'loan', name: 'Bank loan', kind: 'loan', is_cash: false }),
  account({ id: 'deposit', name: 'Room', kind: 'deposit', is_cash: false }),
  account({ id: 'usd', name: 'Dollars', currency: 'USD' }),
]

// As the server sends them back: every field that is not set is null.
const events: Event[] = [
  { type: 'income', to: 'a1', source: 'salary', amount: krw(1500000) },
  { type: 'expense', from: 'usd', paid_by: null, forgiven: null, category: 'food', amount: usd(1250) },
  { type: 'expense', from: null, paid_by: 'p1', forgiven: null, category: 'food', amount: { amount_minor: 1200, currency: 'CNY' } },
  { type: 'expense', from: null, paid_by: null, forgiven: 'p1', category: 'other_x', amount: usd(500) },
  { type: 'card_payment', card: 'card', from: 'a1', amount: krw(9500) },
  { type: 'card_fee', card: 'card', amount: krw(300) },
  { type: 'transfer', from: 'a1', to: 'a2', amount: krw(100000), fee: krw(500) },
  { type: 'transfer', from: 'a1', to: 'a2', amount: krw(100000), fee: null },
  { type: 'lend', from: 'a1', counterparty_id: 'p1', amount: krw(1) },
  { type: 'collect', to: 'a1', counterparty_id: 'p1', amount: krw(1) },
  { type: 'borrow', to: 'a1', counterparty_id: 'p1', loan: null, amount: krw(200000) },
  { type: 'borrow', to: 'a1', counterparty_id: null, loan: 'loan', amount: krw(200000) },
  { type: 'repay', from: 'a1', counterparty_id: null, loan: 'loan', principal: krw(5000), interest: krw(70) },
  { type: 'repay', from: 'a1', counterparty_id: 'p1', loan: null, principal: krw(5000), interest: null },
  { type: 'shared_expense', from: 'card', category: 'food', amount: krw(60000), others: [{ counterparty_id: 'p1', amount: krw(20000) }, { counterparty_id: 'p2', amount: krw(10000) }] },
  { type: 'pay_for', from: 'card', counterparty_id: 'p1', amount: krw(30000) },
  { type: 'refund', to: 'card', amount: krw(3000), refund_of: 'e9', category: null, others: [{ counterparty_id: 'p1', amount: krw(1000) }] },
  { type: 'refund', to: 'a1', amount: krw(3000), refund_of: null, category: 'food', others: [] },
  { type: 'refund', to: 'a1', amount: krw(3000), refund_of: null, category: 'uncategorised', others: [] },
  { type: 'deposit_paid', from: 'a1', deposit: 'deposit', amount: krw(5000000) },
  { type: 'deposit_returned', to: 'a1', deposit: 'deposit', amount: krw(5000000) },
  { type: 'exchange', from: 'usd', from_amount: usd(100000), to: 'a1', to_amount: krw(1400000), fee: usd(250) },
  { type: 'opening_balance', counterparty_id: 'p1', direction: 'owed_by_me', amount: usd(700) },
  { type: 'adjustment', account: 'card', amount: krw(-2000) },
]

it('has an entry of every type to go round', () => {
  expect(new Set([...events.map((e) => e.type), 'forgiven'])).toEqual(new Set(Object.keys(eventForms)))
})

it.each(events.map((e, i) => [`${i} ${e.type}`, e] as const))('round trip: %s', (_, event) => {
  const saved = entry(event, { description: 'Lunch', occurred_on: '2026-12-03' })
  expect(toRequest(toDraft(saved), accounts)).toEqual({ body: { ...event, description: 'Lunch', occurred_on: '2026-12-03' } })
})

it('an expense that is not confirmed goes back without a category', () => {
  const event = { type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'uncategorised', amount: krw(9500) } as const
  expect(toDraft(entry(event)).category).toBe('')
  expect(toRequest(toDraft(entry(event)), accounts).body).toMatchObject({ category: null })
})

const lunch = toDraft(entry({ type: 'expense', from: 'a1', category: 'food', amount: krw(9500) }))

it('names every field that is missing or not an amount', () => {
  const blank = { account: '', second: '', person: '', category: '', amount: '', fee: 'x', occurred_on: '' }
  expect(toRequest({ ...lunch, ...blank }, accounts).errors).toEqual({ occurred_on: 'required', amount: 'required', from: 'required' })
  expect(toRequest({ ...lunch, amount: '12.5' }, accounts).errors).toEqual({ amount: 'invalid' })
  expect(toRequest({ ...lunch, ...blank, type: 'transfer', amount: '1' }, accounts).errors).toEqual({ occurred_on: 'required', from: 'required', to: 'required', fee: 'invalid' })
  expect(toRequest({ ...lunch, type: 'income', category: '' }, accounts).errors).toEqual({ source: 'required' })
  expect(toRequest({ ...lunch, type: 'lend' }, accounts).errors).toEqual({ counterparty_id: 'required' })
  expect(toRequest({ ...lunch, account: 'friend' }, accounts).errors).toEqual({ paid_by: 'required' })
  expect(toRequest({ ...lunch, type: 'forgiven', person: 'p1', category: '' }, accounts).errors).toEqual({ category: 'required' })
})

it('a fee of 0 is no fee', () => {
  expect(toRequest({ ...lunch, type: 'transfer', second: 'a2', fee: '0' }, accounts).body).toMatchObject({ fee: null })
})

it("reads the friends' parts: a blank row is nobody, half a row is an error", () => {
  const bill = { ...lunch, type: 'shared_expense' as const }
  const none = { id: 'x', person: '', amount: '' }
  expect(toRequest({ ...bill, others: [none] }, accounts).errors).toEqual({ others: 'required' })
  expect(toRequest({ ...bill, others: [{ id: '1', person: 'p1', amount: '' }] }, accounts).errors).toEqual({ others: 'required' })
  expect(toRequest({ ...bill, others: [{ id: '1', person: '', amount: '100' }] }, accounts).errors).toEqual({ others: 'required' })
  expect(toRequest({ ...bill, others: [{ id: '1', person: 'p1', amount: '1.5' }] }, accounts).errors).toEqual({ others: 'invalid' })
  expect(toRequest({ ...bill, others: [{ id: '1', person: 'p1', amount: '4,000' }, none] }, accounts).body).toMatchObject({ others: [{ counterparty_id: 'p1', amount: krw(4000) }] })
})

it('a friend with no part in a refund is left out', () => {
  const refund = { ...lunch, type: 'refund' as const, refund_of: 'e9', category: '', others: [{ id: '1', person: 'p1', amount: '0' }] }
  expect(toRequest(refund, accounts).body).toMatchObject({ others: [], category: null })
})

it('my part is what the friends leave', () => {
  const row = (amount: string) => ({ id: '1', person: 'p1', amount })
  expect(myPart({ ...lunch, others: [row('4,000'), row('')] }, 'KRW')).toBe(5500)
  expect(myPart({ ...lunch, amount: 'x' }, 'KRW')).toBeNull()
  expect(myPart({ ...lunch, others: [row('x')] }, 'KRW')).toBeNull()
})

it('suggestCategory ignores case and spaces and returns nothing without a match', () => {
  const expense = (description: string, category: string) => entry({ type: 'expense', from: 'a1', category, amount: krw(1) }, { description })
  const recent = [
    expense('ca  Phe', 'uncategorised'),
    expense('Cà phê', 'coffee'),
    expense('cà phê', 'food'),
    entry({ type: 'income', to: 'a1', source: 'salary', amount: krw(1) }, { description: 'Pay' }),
    expense('', 'rent'),
  ]
  expect(suggestCategory(recent, ' CÀ  phê ')).toBe('coffee')
  expect(suggestCategory(recent, 'cà phê'.normalize('NFD'))).toBe('coffee')
  expect(suggestCategory(recent, 'pay')).toBe('salary')
  expect(suggestCategory(recent, 'ca phe')).toBeUndefined()
  expect(suggestCategory(recent, 'tea')).toBeUndefined()
  expect(suggestCategory(recent, ' ')).toBeUndefined()
})

it('defaults: the account of the newest entry that has one, else the first in the base currency, else the only one', () => {
  const now = new Date('2026-12-22T15:30:00Z')
  const from = (id: string) => entry({ type: 'expense', from: id, category: 'food', amount: krw(1) })
  const paidByFriend = entry({ type: 'expense', from: null, paid_by: 'p1', category: null, amount: krw(1) })
  const account = (recent: Parameters<typeof defaults>[2], type?: Parameters<typeof defaults>[3], own = accounts) => defaults(me, own, recent, type, now).account

  expect(defaults(me, accounts, [], undefined, now)).toMatchObject({ type: 'expense', occurred_on: '2026-12-23', amount: '', category: '', currency: 'KRW', account: 'a1' })
  expect(account([paidByFriend, from('a2'), from('usd')])).toBe('a2')
  expect(account([from('card')])).toBe('card')
  // Income does not arrive on a card.
  expect(account([from('card'), from('a2')], 'income')).toBe('a2')
  expect(account([], 'card_fee')).toBe('card')
  // Not one that is archived.
  expect(account([from('a2')], 'expense', accounts.map((a) => ({ ...a, archived: a.id === 'a2' })))).toBe('a1')
  // In another currency only when there is nothing to choose between.
  const usd = accounts.find((a) => a.id === 'usd')!
  expect(account([], 'expense', [usd])).toBe('usd')
  expect(account([], 'expense', [usd, { ...usd, id: 'usd2' }])).toBe('')
  expect(account([], 'expense', [usd, { ...usd, id: 'old', archived: true }])).toBe('usd')
  expect(account([], 'expense', [{ ...usd, archived: true }])).toBe('')
  expect(account([], 'card_fee', [usd])).toBe('')
})
