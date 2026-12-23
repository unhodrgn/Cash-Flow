import { account, entry } from '@/test/app'
import { expect, it } from 'vitest'
import { amountOf, peopleOf } from './entryView'

const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })
const post = (account_id: string, amount_minor: number) => ({ account_id, amount: krw(amount_minor) })
const accounts = [account(), account({ id: 'a2' }), account({ id: 'card', kind: 'credit_card' })]

const bill = entry({ type: 'shared_expense', from: 'a1', category: 'food', amount: krw(60000), others: [{ counterparty_id: 'p1', amount: krw(20000) }, { counterparty_id: 'p2', amount: krw(10000) }] })

it('an amount has the sign of what the entry does to the money of the user', () => {
  const of = (event: Parameters<typeof entry>[0]) => amountOf(entry(event), accounts, {})
  expect(of({ type: 'expense', from: 'a1', amount: krw(5) })).toEqual({ amount: krw(-5), signed: true })
  expect(amountOf(bill, accounts, {})).toEqual({ amount: krw(-60000), signed: true })
  expect(of({ type: 'repay', from: 'a1', counterparty_id: 'p1', principal: krw(5) })).toEqual({ amount: krw(-5), signed: true })
  expect(of({ type: 'income', to: 'a1', source: 'salary', amount: krw(5) })).toEqual({ amount: krw(5), signed: true })
  expect(of({ type: 'refund', to: 'a1', amount: krw(5) })).toEqual({ amount: krw(5), signed: true })
  // Between the user's own accounts.
  expect(of({ type: 'transfer', from: 'a1', to: 'a2', amount: krw(5) })).toEqual({ amount: krw(5), signed: false })
  expect(of({ type: 'card_payment', from: 'a1', card: 'card', amount: krw(5) })).toEqual({ amount: krw(5), signed: false })
  expect(of({ type: 'adjustment', account: 'a1', amount: krw(-5) })).toEqual({ amount: krw(-5), signed: true })
  expect(of({ type: 'opening_balance', counterparty_id: 'p1', direction: 'owed_by_me', amount: krw(5) })).toEqual({ amount: krw(-5), signed: true })
})

it('on an account it is the change of the shown balance, fee included', () => {
  const transfer = { ...entry({ type: 'transfer', from: 'a1', to: 'a2', amount: krw(1000), fee: krw(50) }), postings: [post('a1', -1000), post('a1', -50), post('a2', 1000), post('fees', 50)] }
  expect(amountOf(transfer, accounts, { account_id: 'a1' })).toEqual({ amount: krw(-1050), signed: true })
  expect(amountOf(transfer, accounts, { account_id: 'a2' })).toEqual({ amount: krw(1000), signed: true })
  const bought = { ...entry({ type: 'expense', from: 'card', amount: krw(700) }), postings: [post('food', 700), post('card', -700)] }
  // What is owed goes up.
  expect(amountOf(bought, accounts, { account_id: 'card' })).toEqual({ amount: krw(700), signed: true })
})

it("an own account's opening balance has no event", () => {
  const opening = { ...entry({ type: 'adjustment', account: 'x', amount: krw(1) }), type: 'opening_balance', event: null, postings: [post('equity', 400), post('card', -400)] }
  expect(amountOf(opening, accounts, {})).toEqual({ amount: krw(400), signed: true })
})

it('with a person it is the change of what they owe', () => {
  const change = (event: Parameters<typeof entry>[0], counterparty_id = 'p1') => amountOf(entry(event), accounts, { counterparty_id }).amount.amount_minor
  expect(amountOf(bill, accounts, { counterparty_id: 'p2' })).toEqual({ amount: krw(10000), signed: true })
  expect(change({ type: 'expense', paid_by: 'p1', amount: krw(5) })).toBe(-5)
  expect(change({ type: 'expense', forgiven: 'p1', category: 'food', amount: krw(5) })).toBe(-5)
  expect(change({ type: 'lend', from: 'a1', counterparty_id: 'p1', amount: krw(5) })).toBe(5)
  expect(change({ type: 'pay_for', from: 'a1', counterparty_id: 'p1', amount: krw(5) })).toBe(5)
  expect(change({ type: 'collect', to: 'a1', counterparty_id: 'p1', amount: krw(5) })).toBe(-5)
  expect(change({ type: 'borrow', to: 'a1', counterparty_id: 'p1', amount: krw(5) })).toBe(-5)
  expect(change({ type: 'repay', from: 'a1', counterparty_id: 'p1', principal: krw(5), interest: krw(1) })).toBe(5)
  expect(change({ type: 'refund', to: 'a1', amount: krw(9), refund_of: 'x', others: [{ counterparty_id: 'p1', amount: krw(4) }] })).toBe(-4)
  expect(change({ type: 'opening_balance', counterparty_id: 'p1', direction: 'owed_by_me', amount: krw(5) })).toBe(-5)
})

it('names everybody in an entry', () => {
  expect(peopleOf(bill)).toEqual(['p1', 'p2'])
  expect(peopleOf(entry({ type: 'expense', paid_by: 'p1', amount: krw(5) }))).toEqual(['p1'])
  expect(peopleOf(entry({ type: 'borrow', to: 'a1', counterparty_id: null, loan: 'l', amount: krw(5) }))).toEqual([])
})
