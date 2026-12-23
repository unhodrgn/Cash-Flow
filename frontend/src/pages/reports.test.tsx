import { account, calls, click, failure, json, me, renderAt, serve } from '@/test/app'
import { focusManager } from '@tanstack/react-query'
import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']
type Row = [Schemas['CashRow'], number, string?]

const CASH_FLOW = 'GET /api/v1/reports/cash-flow'

const category = (key: string, over: object = {}) => ({ key, kind: 'expense', name: null, parent_key: null, archived: false, ...over })
const categories = [category('rent'), category('food'), category('own1', { name: 'Cats' }), category('salary', { kind: 'income' }), category('part_time', { kind: 'income' })]

function flow(opening: number, rows: Row[] = [], { currency = 'KRW', added = 0 } = {}): Schemas['CashFlow'] {
  const money = (amount_minor: number) => ({ amount_minor, currency })
  const into = ['income', 'collected', 'borrowed', 'refund', 'deposit_returned', 'exchange_in', 'transfer_in', 'adjustment_in']
  const sum = (isIn: boolean) => rows.filter(([row]) => into.includes(row) === isIn).reduce((total, [, amount]) => total + amount, 0)
  const net = sum(true) - sum(false)
  return {
    currency, opening: money(opening), accounts_added: money(added), inflow: money(sum(true)), outflow: money(sum(false)), net: money(net), closing: money(opening + added + net),
    rows: rows.map(([row, amount, category_key]) => ({ row, amount: money(amount), category_key })),
  }
}

/** Spec §9. */
const january = flow(1000000, [['income', 1500000, 'salary'], ['collected', 20000], ['expense', 350000, 'rent'], ['card_payment', 60000], ['lent', 30000]])

type Months = Record<string, Schemas['CashFlow'][] | Response>

/** Answers each month from `months`, any other with an empty table. */
function start(months: Months, over: Parameters<typeof serve>[0] = {}) {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    [CASH_FLOW]: (_, req) => {
      const answer = months[new URL(req.url).searchParams.get('from')!.slice(0, 7)] ?? [flow(0)]
      return answer instanceof Response ? answer.clone() : json(200, answer)
    },
    ...over,
  })
}

const months = () => screen.getAllByRole('columnheader').map((th) => th.textContent).filter((text) => /\d/.test(text))
const cells = async (name: string, table = 0) =>
  within(within((await screen.findAllByRole('table'))[table]).getByRole('rowheader', { name }).closest('tr')!).getAllByRole('cell').map((td) => td.textContent)
const isOff = (name: string) => (screen.getByRole('button', { name }) as HTMLButtonElement).disabled

// Already the 23rd of December in Seoul.
beforeEach(() => void vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-22T15:30:00Z') }))
afterEach(() => {
  vi.useRealTimers()
  focusManager.setFocused(undefined)
})

it('spec example', async () => {
  start({ '2026-01': [january] })
  renderAt('/reports?month=2026-01')
  const last = async (name: string) => (await cells(name)).at(-1)
  expect(await last('Opening cash')).toBe('₩1,000,000')
  expect(await last('Income')).toBe('₩1,500,000')
  expect(await last('Salary')).toBe('₩1,500,000')
  expect(await last('Debts collected')).toBe('₩20,000')
  expect(await last('Total money in')).toBe('₩1,520,000')
  expect(await last('Paid expenses')).toBe('₩350,000')
  expect(await last('Rent')).toBe('₩350,000')
  expect(await last('Card payments')).toBe('₩60,000')
  expect(await last('Lent or paid for friends')).toBe('₩30,000')
  expect(await last('Total money out')).toBe('₩440,000')
  expect(await last('Net cash flow')).toBe('+₩1,080,000')
  expect(await last('Closing cash')).toBe('₩2,080,000')
  // The order of spec §8.2; no line for accounts added, as there were none.
  expect(screen.getAllByRole('rowheader').map((th) => th.textContent)).toEqual([
    'Opening cash', 'Money in', 'Income', 'Salary', 'Debts collected', 'Total money in',
    'Money out', 'Paid expenses', 'Rent', 'Card payments', 'Lent or paid for friends', 'Total money out', 'Net cash flow', 'Closing cash',
  ])
})

it('the subtotal adds up its categories, and a category of the user has its name', async () => {
  start({ '2026-12': [flow(0, [['income', 700, 'salary'], ['income', 300, 'part_time'], ['expense', 40, 'own1'], ['expense', 2, 'rent']])] })
  renderAt('/reports')
  expect((await cells('Income')).at(-1)).toBe('₩1,000')
  expect((await cells('Paid expenses')).at(-1)).toBe('₩42')
  expect((await cells('Cats')).at(-1)).toBe('₩40')
  expect((await cells('Rent')).at(-1)).toBe('₩2')
})

it('six months end at the chosen one', async () => {
  start({})
  renderAt('/reports?month=2026-03')
  await screen.findByRole('table')
  expect(months()).toEqual(['Oct 2025', 'Nov 2025', 'Dec 2025', 'Jan 2026', 'Feb 2026', 'Mar 2026'])
  expect(calls().filter((c) => c === CASH_FLOW)).toHaveLength(6)
  click('Earlier month')
  await waitFor(() => expect(months().at(-1)).toBe('Feb 2026'))
  click('Later month')
  await waitFor(() => expect(months().at(-1)).toBe('Mar 2026'))
})

it.each(['', '?month=2026-13', '?month=soon', '?month=2027-01'])('"%s" ends at the current month', async (query) => {
  start({})
  renderAt(`/reports${query}`)
  await screen.findByRole('table')
  expect(months()).toEqual(['Jul 2026', 'Aug 2026', 'Sep 2026', 'Oct 2026', 'Nov 2026', 'Dec 2026to today'])
})

it('the current month is that of the profile time zone', async () => {
  vi.setSystemTime(new Date('2026-12-31T15:30:00Z')) // 2027 in Seoul
  start({})
  renderAt('/reports')
  await screen.findByRole('table')
  expect(months().at(-1)).toBe('Jan 2027to today')
})

it('next is off at the current month', async () => {
  start({})
  renderAt('/reports?month=2026-11')
  await screen.findByRole('table')
  expect(isOff('Later month')).toBe(false)
  click('Later month')
  await waitFor(() => expect(months().at(-1)).toBe('Dec 2026to today'))
  expect(isOff('Later month')).toBe(true)
})

it('a month without a row shows a dash', async () => {
  start({ '2026-11': [flow(0, [['refund', 500]])] })
  renderAt('/reports')
  expect(await cells('Refunds')).toEqual(['–', '–', '–', '–', '₩500', '–'])
})

it('accounts added show if any month has them', async () => {
  start({ '2026-11': [flow(0, [], { added: 5000 })] })
  renderAt('/reports')
  expect(await cells('Accounts added')).toEqual(['–', '–', '–', '–', '₩5,000', '–'])
})

it('cash that went down has a minus', async () => {
  start({ '2026-12': [flow(100, [['adjustment_out', 300]])] })
  renderAt('/reports')
  expect((await cells('Net cash flow')).at(-1)).toBe('-₩300')
  expect((await cells('Closing cash')).at(-1)).toBe('-₩200')
})

it('amount opens its entries', async () => {
  start({ '2026-01': [january], '2025-11': [flow(0, [['lent', 7]])] })
  renderAt('/reports?month=2026-01')
  await screen.findByRole('table')
  const href = (name: string) => screen.getAllByRole('link', { name }).map((a) => a.getAttribute('href'))
  expect(href('₩350,000')).toEqual(['/entries?cash_row=expense&category=rent&currency=KRW&from=2026-01-01&to=2026-01-31'])
  expect(href('₩60,000')).toEqual(['/entries?cash_row=card_payment&currency=KRW&from=2026-01-01&to=2026-01-31'])
  expect(href('₩7')).toEqual(['/entries?cash_row=lent&currency=KRW&from=2025-11-01&to=2025-11-30'])
  // One link per category or row; figures that are sums of rows have none.
  expect(within(screen.getByRole('table')).getAllByRole('link')).toHaveLength(6)
})

it('one failed month', async () => {
  start({ '2026-01': [january], '2025-10': failure(500, 'internal') })
  renderAt('/reports?month=2026-01')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  expect(screen.queryByRole('table')).toBeNull()
  // The user can still go to other months.
  expect(isOff('Earlier month')).toBe(false)
})

it('categories that do not load are an error, not missing names', async () => {
  start({ '2026-12': [january] }, { 'GET /api/v1/categories': () => failure(500, 'internal') })
  renderAt('/reports')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  expect(screen.queryByRole('table')).toBeNull()
})

it('saved data stays when a reload fails', async () => {
  const data: Months = { '2026-12': [january] }
  start(data)
  renderAt('/reports')
  await screen.findByRole('table')
  expect(screen.queryByRole('alert')).toBeNull()
  data['2026-12'] = failure(500, 'internal')
  focusManager.setFocused(false)
  focusManager.setFocused(true)
  expect((await screen.findByRole('alert')).textContent).toBe("Couldn't load the latest numbers. These may be out of date.")
  expect((await cells('Closing cash')).at(-1)).toBe('₩2,080,000')
})

it('no cash account', async () => {
  start({}, { [CASH_FLOW]: () => json(200, []), 'GET /api/v1/accounts': () => json(200, [account({ is_cash: false })]) })
  renderAt('/reports')
  expect(await screen.findByText(/^None of your accounts counts as your cash yet/)).toBeTruthy()
  expect(within(screen.getByRole('main')).getByRole('link', { name: 'Accounts' }).getAttribute('href')).toBe('/accounts')
  expect(screen.queryByRole('table')).toBeNull()
})

it('each currency has its table', async () => {
  const both = [flow(100), flow(1250, [['exchange_out', 250]], { currency: 'CNY' })]
  start(Object.fromEntries(['2026-07', '2026-08', '2026-09', '2026-10', '2026-11', '2026-12'].map((m) => [m, both])))
  renderAt('/reports')
  expect((await cells('Opening cash', 0)).at(-1)).toBe('₩100')
  expect((await cells('Opening cash', 1)).at(-1)).toBe('CN¥12.50')
  expect(screen.getAllByRole('table')).toHaveLength(2)
  expect(screen.getByRole('table', { name: 'KRW' })).toBeTruthy()
  expect(within(screen.getByRole('table', { name: 'CNY' })).getAllByRole('link', { name: 'CN¥2.50' })[0].getAttribute('href')).toMatch(/currency=CNY/)
})

it('the menu leads to the reports and says how they count', async () => {
  start({})
  renderAt('/')
  const menu = await screen.findByRole('navigation', { name: 'Main menu' })
  within(menu).getByRole('link', { name: 'Reports' }).click()
  await screen.findByRole('table')
  expect(within(menu).getByRole('link', { name: 'Reports' }).getAttribute('aria-current')).toBe('page')
  expect(screen.getByText(/A card purchase counts here when you pay the card/)).toBeTruthy()
})
