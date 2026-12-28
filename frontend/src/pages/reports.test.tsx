import { account, calls, click, entry, failure, json, me, renderAt, serve, type } from '@/test/app'
import { focusManager } from '@tanstack/react-query'
import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']
type Row = [Schemas['CashRow'], number, string?]

const CASH_FLOW = 'GET /api/v1/reports/cash-flow'
const CONSUMPTION = 'GET /api/v1/reports/consumption'
const BALANCE_SHEET = 'GET /api/v1/reports/balance-sheet'
const STALE = "Couldn't load the latest numbers. These may be out of date."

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

type Months = Record<string, Schemas['CashFlow'][] | Schemas['CashFlowReport'] | Response>

/** Answers each month from `months`, any other with an empty table. */
function start(months: Months, over: Parameters<typeof serve>[0] = {}) {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    [CASH_FLOW]: (_, req) => {
      const answer = months[new URL(req.url).searchParams.get('from')!.slice(0, 7)] ?? [flow(0)]
      if (answer instanceof Response) return answer.clone()
      return json(200, Array.isArray(answer) ? { currencies: answer, converted: null } : answer)
    },
    ...over,
  })
}

const months = () => screen.getAllByRole('columnheader').map((th) => th.textContent).filter((text) => /\d/.test(text))
const cells = async (name: string, table = 0) =>
  within(within((await screen.findAllByRole('table'))[table]).getByRole('rowheader', { name }).closest('tr')!).getAllByRole('cell').map((td) => td.textContent)
/** What coming back to the window does: the reports load again. */
function refocus() {
  focusManager.setFocused(false)
  focusManager.setFocused(true)
}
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
  refocus()
  expect((await screen.findByRole('alert')).textContent).toBe(STALE)
  expect((await cells('Closing cash')).at(-1)).toBe('₩2,080,000')
})

it('no cash account', async () => {
  start({}, { [CASH_FLOW]: () => json(200, { currencies: [], converted: null }), 'GET /api/v1/accounts': () => json(200, [account({ is_cash: false })]) })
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
  // Why a month can open with more than the one before it closed with.
  expect(screen.getByText(/An account opened on the 1st is already in the opening cash of that month/)).toBeTruthy()
})

const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })

/** Each category as [key, own, its children]. */
function spent(list: [string, number, Record<string, number>?][]): Schemas['Consumption'] {
  const categories = list.map(([key, own, children = {}]) => ({
    key, own: krw(own), total: krw(own + Object.values(children).reduce((a, b) => a + b, 0)), children: Object.entries(children).map(([key, n]) => ({ key, total: krw(n) })),
  }))
  return { currency: 'KRW', total: krw(categories.reduce((sum, c) => sum + c.total.amount_minor, 0)), categories }
}

type Answer = Schemas['Consumption'][] | Schemas['ConsumptionReport'] | Response

/** Answers the ranges `from..to` in `ranges`, any other with no spending. */
function startSpending(ranges: Record<string, Answer>, over: Parameters<typeof serve>[0] = {}) {
  start({}, {
    'GET /api/v1/categories': () => json(200, [category('living'), category('food', { parent_key: 'living' }), category('coffee', { parent_key: 'living' }), category('uncategorised'), category('rent')]),
    [CONSUMPTION]: (_, req) => {
      const q = new URL(req.url).searchParams
      const answer = ranges[`${q.get('from')}..${q.get('to')}`] ?? []
      if (answer instanceof Response) return answer.clone()
      return json(200, Array.isArray(answer) ? { currencies: answer, converted: null } : answer)
    },
    ...over,
  })
}
const DECEMBER = '2026-12-01..2026-12-31'
/** The paragraph of a total: its dates and its amount are apart. */
const totalLine = (text: string) => (_: string, el: Element | null) => el?.tagName === 'P' && el.textContent === text
const item = async (name: string) => (await screen.findByText(name)).closest('li')!
const width = (li: HTMLElement) => li.querySelector<HTMLElement>('[data-bar]')?.style.width
const linkIn = (li: HTMLElement, name: string) => within(li).getByRole('link', { name }).getAttribute('href')

it('spending by category', async () => {
  startSpending({ [DECEMBER]: [spent([['rent', 8000], ['living', 1000, { food: 2500, coffee: 500 }]])] })
  renderAt('/reports/spending')
  expect(await screen.findByText(totalLine('Dec 1, 2026 – Dec 23, 2026: ₩12,000'))).toBeTruthy()
  const rent = await item('Rent')
  expect(width(rent)).toBe('100%')
  expect(linkIn(rent, '₩8,000')).toBe('/entries?category=rent&currency=KRW&from=2026-12-01&to=2026-12-31')
  expect(rent.querySelector('details')).toBeNull()
  const living = await item('Living costs')
  expect(width(living)).toBe('50%')
  expect(linkIn(living, '₩4,000')).toBe('/entries?category=living&currency=KRW&from=2026-12-01&to=2026-12-31')
  // It opens to what is in it, on the same scale.
  expect(within(living).getByText('Inside Living costs').tagName).toBe('SUMMARY')
  const food = await item('Food')
  expect(living.contains(food)).toBe(true)
  expect(width(food)).toBe('31.25%')
  expect(linkIn(food, '₩2,500')).toBe('/entries?category=food&currency=KRW&from=2026-12-01&to=2026-12-31')
  // The list of the parent already holds these.
  const rest = await item('Without subcategory')
  expect(rest.textContent).toBe('Without subcategory₩1,000')
  expect(within(rest).queryByRole('link')).toBeNull()
})

it('a parent with nothing put directly on it has no such line', async () => {
  startSpending({ [DECEMBER]: [spent([['living', 0, { food: 10 }]])] })
  renderAt('/reports/spending')
  await item('Food')
  expect(screen.queryByText('Without subcategory')).toBeNull()
})

it('negative category has no bar', async () => {
  startSpending({ [DECEMBER]: [spent([['rent', 100], ['living', 0, { food: -300 }]])] })
  renderAt('/reports/spending')
  const living = await item('Living costs')
  expect(within(living).getAllByText('-₩300')).toHaveLength(2)
  expect(width(living)).toBeUndefined()
  expect(width(await item('Rent'))).toBe('100%')
  expect(screen.getByText(totalLine('Dec 1, 2026 – Dec 23, 2026: -₩200'))).toBeTruthy()
})

it.each([
  // More than every top-level category, as its sibling got a refund.
  [-200, '100%', '25%'],
  // The parent is at 0 or below, and nothing else sets a scale above 0.
  [-300, '100%', '25%'],
  [-400, '100%', '25%'],
])('a child larger than its parent stays inside the page: sibling at %i', async (coffee, food, rent) => {
  startSpending({ [DECEMBER]: [spent([['living', 0, { food: 300, coffee }], ['rent', 75]])] })
  renderAt('/reports/spending')
  expect(width(await item('Food'))).toBe(food)
  expect(width(await item('Rent'))).toBe(rent)
  expect(width(await item('Coffee & drinks'))).toBeUndefined()
})

it('what is put directly on a parent stays inside the page too', async () => {
  startSpending({ [DECEMBER]: [spent([['living', 300, { food: -300 }]])] })
  renderAt('/reports/spending')
  expect(width(await item('Without subcategory'))).toBe('100%')
})

it('uncategorised spending leads to what is to confirm', async () => {
  startSpending({ [DECEMBER]: [spent([['uncategorised', 100], ['rent', 50]])] })
  renderAt('/reports/spending')
  expect(linkIn(await item('Uncategorised'), 'To confirm')).toBe('/entries?status=to_confirm')
  expect(within(await item('Rent')).queryByRole('link', { name: 'To confirm' })).toBeNull()
})

it('comparison names its dates', async () => {
  startSpending({ [DECEMBER]: [spent([['rent', 100]])], '2026-11-01..2026-11-23': [spent([['rent', 70]])] })
  renderAt('/reports/spending')
  expect((await screen.findByText(/Nov 1, 2026/)).closest('p')!.textContent).toBe('Nov 1, 2026 – Nov 23, 2026: ₩70')
  expect(screen.getByText(/Dec 1, 2026/).closest('p')!.textContent).toBe('Dec 1, 2026 – Dec 23, 2026: ₩100')
})

it('a month that ended is compared with the whole one before it, also without spending there', async () => {
  startSpending({ '2026-11-01..2026-11-30': [spent([['rent', 100]])] })
  renderAt('/reports/spending?month=2026-11')
  expect((await screen.findByText(/Oct 1, 2026/)).closest('p')!.textContent).toBe('Oct 1, 2026 – Oct 31, 2026: ₩0')
  expect(screen.getByText(/Nov 1, 2026/).closest('p')!.textContent).toBe('Nov 1, 2026 – Nov 30, 2026: ₩100')
  click('Later month')
  expect(await screen.findByText('No spending in this month')).toBeTruthy()
})

it('comparison fails alone', async () => {
  startSpending({ [DECEMBER]: [spent([['rent', 100]])], '2026-11-01..2026-11-23': failure(500, 'internal') })
  renderAt('/reports/spending')
  expect((await screen.findByRole('alert')).textContent).toBe("Couldn't load the month before to compare")
  expect(linkIn(await item('Rent'), '₩100')).toBeTruthy()
  // A missing comparison is not 0.
  expect(screen.queryByText(/Nov 1, 2026/)).toBeNull()
})

it('spending that does not load is an error', async () => {
  startSpending({ [DECEMBER]: failure(500, 'internal') })
  renderAt('/reports/spending')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  expect(screen.queryByText('No spending in this month')).toBeNull()
})

const line = (id: string, name: string, n: number) => ({ id, name, amount: krw(n) })
/** Spec §9. */
const endOfJanuary: Schemas['BalanceSheet'] = {
  currency: 'KRW', assets: krw(2090000), liabilities: krw(40000), net_worth: krw(2050000),
  groups: [
    { group: 'cash', total: krw(2080000), lines: [line('a1', 'Shinhan', 2080000)] },
    { group: 'receivables', total: krw(10000), lines: [line('p1', 'Lan', 10000)] },
    { group: 'cards', total: krw(40000), lines: [line('c1', 'Visa', 40000)] },
  ],
}

/** Answers each date from `sheets`, any other with nothing. */
const startNetWorth = (sheets: Record<string, Schemas['BalanceSheet'][] | Schemas['BalanceSheetReport'] | Response>) =>
  start({}, { [BALANCE_SHEET]: (_, req) => {
    const answer = sheets[new URL(req.url).searchParams.get('on')!] ?? []
    if (answer instanceof Response) return answer.clone()
    return json(200, Array.isArray(answer) ? { currencies: answer, converted: null } : answer)
  } })
const lines = async () => (await screen.findByRole('table'), screen.getAllByRole('row').map((tr) => tr.textContent))

it('net worth of the spec example', async () => {
  startNetWorth({ '2026-01-31': [endOfJanuary] })
  renderAt('/reports/net-worth?on=2026-01-31')
  expect(await lines()).toEqual([
    'My cash₩2,080,000', 'Shinhan₩2,080,000', 'Owed to me₩10,000', 'Lan₩10,000', 'Total assets₩2,090,000',
    'Credit cards₩40,000', 'Visa₩40,000', 'Total debts₩40,000', 'Net worth₩2,050,000',
  ])
  expect(screen.getByRole('table', { name: 'KRW · Jan 31, 2026' })).toBeTruthy()
  const href = (name: string) => screen.getByRole('link', { name }).getAttribute('href')
  expect([href('Shinhan'), href('Lan'), href('Visa')]).toEqual(['/accounts/a1', '/people/p1', '/accounts/c1'])
})

it('overpaid card shows a minus', async () => {
  startNetWorth({ '2026-12-23': [{ ...endOfJanuary, liabilities: krw(-5000), groups: [{ group: 'cards', total: krw(-5000), lines: [line('c1', 'Visa', -5000)] }] }] })
  renderAt('/reports/net-worth')
  expect(await lines()).toContain('Visa-₩5,000')
  expect(await lines()).toContain('Total debts-₩5,000')
})

const date = () => screen.getByLabelText('Date') as HTMLInputElement

it('another date asks again', async () => {
  startNetWorth({ '2026-12-23': [], '2026-01-31': [endOfJanuary] })
  renderAt('/reports/net-worth')
  expect(await screen.findByText('No balances on this date')).toBeTruthy()
  expect([date().value, date().max]).toEqual(['2026-12-23', '2026-12-23'])
  type('Date', '2026-01-31')
  expect(await screen.findByRole('table', { name: 'KRW · Jan 31, 2026' })).toBeTruthy()
  // The tab leads back to today, and the field follows.
  fireEvent.click(screen.getByRole('link', { name: 'Net worth' }))
  await waitFor(() => expect(date().value).toBe('2026-12-23'))
})

it('a date still being typed or in the future is not asked for', async () => {
  startNetWorth({ '2026-12-23': [endOfJanuary] })
  renderAt('/reports/net-worth')
  await screen.findByRole('table')
  for (const value of ['0002-01-31', '', '2026-12-24']) type('Date', value)
  // What was typed stays, with the reason; the table still tells its own date.
  expect(date().value).toBe('2026-12-24')
  expect(screen.getByText("The date can't be in the future")).toBeTruthy()
  expect(screen.getByRole('table', { name: 'KRW · Dec 23, 2026' })).toBeTruthy()
  expect(calls().filter((c) => c === BALANCE_SHEET)).toHaveLength(1)
})

it.each(['soon', '2027-01-01', '0002-01-01', '2026-02-30'])('net worth on "%s" is that of today', async (on) => {
  startNetWorth({ '2026-12-23': [endOfJanuary] })
  renderAt(`/reports/net-worth?on=${on}`)
  expect(await screen.findByRole('table', { name: 'KRW · Dec 23, 2026' })).toBeTruthy()
})

it('net worth that does not load is an error; saved figures stay', async () => {
  const sheets: Parameters<typeof startNetWorth>[0] = { '2026-12-23': [endOfJanuary], '2026-12-22': failure(500, 'internal') }
  startNetWorth(sheets)
  renderAt('/reports/net-worth?on=2026-12-22')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  type('Date', '2026-12-23')
  await screen.findByRole('table')
  expect(screen.queryByRole('alert')).toBeNull()
  sheets['2026-12-23'] = failure(500, 'internal')
  refocus()
  expect((await screen.findByRole('alert')).textContent).toBe(STALE)
  expect(screen.getByRole('table')).toBeTruthy()
})

it('the tabs lead to each report', async () => {
  startSpending({ [DECEMBER]: [spent([['rent', 100]])] }, { [BALANCE_SHEET]: () => json(200, { currencies: [endOfJanuary], converted: null }) })
  renderAt('/reports')
  const tabs = within(await screen.findByRole('navigation', { name: 'Reports' }))
  fireEvent.click(tabs.getByRole('link', { name: 'Spending' }))
  await item('Rent')
  expect(screen.getByRole('link', { name: 'Spending' }).getAttribute('aria-current')).toBe('page')
  expect(screen.getByRole('link', { name: 'Cash flow' }).getAttribute('aria-current')).toBeNull()
  fireEvent.click(screen.getByRole('link', { name: 'Net worth' }))
  await screen.findByRole('table', { name: 'KRW · Dec 23, 2026' })
})

it('a save refreshes the reports', async () => {
  let amount = 9500
  const lunch = () => entry({ type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'rent', amount: krw(amount) }, { id: 'lunch', description: 'Lunch', postings: [{ account_id: 'a1', amount: krw(-amount) }, { account_id: 'x', category_key: 'rent', amount: krw(amount) }] })
  startSpending({}, {
    'GET /api/v1/accounts': () => json(200, [account()]),
    [CONSUMPTION]: () => json(200, { currencies: [spent([['rent', amount]])], converted: null }),
    'GET /api/v1/entries': () => json(200, { items: [{ ...lunch(), counted: krw(amount) }] }),
    'GET /api/v1/entries/lunch': () => json(200, lunch()),
    'PUT /api/v1/entries/lunch': (body) => {
      amount = (body as { amount: { amount_minor: number } }).amount.amount_minor
      return json(200, lunch())
    },
  })
  renderAt('/reports/spending')
  fireEvent.click(await within(await item('Rent')).findByRole('link', { name: '₩9,500' }))
  fireEvent.click(await screen.findByRole('link', { name: /Lunch/ }))
  await screen.findByRole('button', { name: 'Save' })
  type('Amount', '9000')
  click('Save')
  await screen.findByText('Saved')
  fireEvent.click(within(screen.getByRole('navigation', { name: 'Main menu' })).getByRole('link', { name: 'Reports' }))
  fireEvent.click(await screen.findByRole('link', { name: 'Spending' }))
  expect(await within(await item('Rent')).findByRole('link', { name: '₩9,000' })).toBeTruthy()
})

const rate = (from: string, to: string, value: string, date: string, source: Schemas['RateSource'] = 'user'): Schemas['RateView'] => ({
  from, to, rate: value, date, source,
})

const cnyFlow = flow(200000, [['exchange_out', 100000], ['expense', 1000, 'fees_interest']], { currency: 'CNY' })
const cnySpent = (amount: number): Schemas['Consumption'] => ({
  currency: 'CNY',
  total: { amount_minor: amount, currency: 'CNY' },
  categories: [{ key: 'fees_interest', own: { amount_minor: amount, currency: 'CNY' }, total: { amount_minor: amount, currency: 'CNY' }, children: [] }],
})
const cnySheet: Schemas['BalanceSheet'] = {
  currency: 'CNY',
  assets: { amount_minor: 99000, currency: 'CNY' },
  liabilities: { amount_minor: 5000, currency: 'CNY' },
  net_worth: { amount_minor: 94000, currency: 'CNY' },
  groups: [],
}

it('converted cash flow', async () => {
  const janReport: Schemas['CashFlowReport'] = {
    currencies: [flow(1000000, [['exchange_in', 190000]]), cnyFlow],
    converted: {
      opening: krw(1380000),
      accounts_added: krw(0),
      inflow: krw(0),
      outflow: krw(2000),
      net: krw(-2000),
      fx_effect: krw(10000),
      closing: krw(1388000),
      rates: [rate('CNY', 'KRW', '200', '2026-01-31')],
    },
  }
  const decReport: Schemas['CashFlowReport'] = {
    currencies: [flow(1000000), flow(200000, [], { currency: 'CNY' })],
    converted: {
      opening: krw(1375000),
      accounts_added: krw(5000),
      inflow: krw(0),
      outflow: krw(0),
      net: krw(0),
      fx_effect: krw(0),
      closing: krw(1380000),
      rates: [rate('CNY', 'KRW', '190', '2025-12-31')],
    },
  }
  start({ '2025-12': decReport, '2026-01': janReport })
  renderAt('/reports?month=2026-01')

  const table = (await screen.findAllByRole('table'))[0]
  expect(table.getAttribute('aria-labelledby')).toBe(screen.getByRole('heading', { name: 'Total in KRW' }).id)
  const last = (name: string) => within(within(table).getByRole('rowheader', { name }).closest('tr')!).getAllByRole('cell').at(-1)?.textContent
  expect(last('Opening cash')).toBe('₩1,380,000')
  expect(last('Accounts added')).toBe('–')
  expect(last('Money in')).toBe('₩0')
  expect(last('Money out')).toBe('₩2,000')
  expect(last('Net cash flow')).toBe('-₩2,000')
  expect(last('Effect of exchange rates')).toBe('+₩10,000')
  expect(last('Closing cash')).toBe('₩1,388,000')
  expect(within(table).queryByText(/1 CNY =/)).toBeNull()
  const used = screen.getByText('Rates used').closest('details')!
  expect(within(used).getAllByRole('listitem', { hidden: true }).map((li) => li.textContent)).toEqual([
    '1 CNY = 200 KRW · Jan 31, 2026 · your rate',
    '1 CNY = 190 KRW · Dec 31, 2025 · your rate',
  ])
  expect(within(table).queryAllByRole('link')).toHaveLength(0)
  expect(screen.getByText(/Exchanges between your own cash accounts/)).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Exchange rates' }).getAttribute('href')).toBe('/rates')
})

it('converted spending', async () => {
  startSpending({
    [DECEMBER]: {
      currencies: [cnySpent(1000)],
      converted: { total: krw(2000), rates: [rate('CNY', 'KRW', '200', '2026-12-23')] },
    },
    '2026-11-01..2026-11-23': {
      currencies: [cnySpent(1000)],
      converted: { total: krw(1900), rates: [rate('CNY', 'KRW', '190', '2026-11-23')] },
    },
  })
  renderAt('/reports/spending')
  const totalHeading = await screen.findByRole('heading', { name: 'Total in KRW' })
  const cnyHeading = screen.getByRole('heading', { name: 'CNY' })
  expect(totalHeading.compareDocumentPosition(cnyHeading) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  expect(screen.getByText(totalLine('Dec 1, 2026 – Dec 23, 2026: ₩2,000'))).toBeTruthy()
  expect(screen.getByText(totalLine('Nov 1, 2026 – Nov 23, 2026: ₩1,900'))).toBeTruthy()
  expect(screen.getByText('1 CNY = 200 KRW · Dec 23, 2026 · your rate')).toBeTruthy()
  expect(screen.getByText('1 CNY = 190 KRW · Nov 23, 2026 · your rate')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Exchange rates' }).getAttribute('href')).toBe('/rates')
})

it('converted net worth', async () => {
  startNetWorth({
    '2026-01-31': {
      currencies: [endOfJanuary, cnySheet],
      converted: {
        assets: krw(1388000),
        liabilities: krw(10000),
        net_worth: krw(1378000),
        rates: [rate('CNY', 'KRW', '200', '2026-01-31')],
      },
    },
  })
  renderAt('/reports/net-worth?on=2026-01-31')
  const tables = await screen.findAllByRole('table')
  expect(tables[0].getAttribute('aria-labelledby')).toBe(screen.getByRole('heading', { name: 'Total in KRW' }).id)
  expect(within(tables[0]).getAllByRole('row').map((tr) => tr.textContent)).toEqual([
    'Total assets₩1,388,000',
    'Total debts₩10,000',
    'Net worth₩1,378,000',
  ])
  expect(screen.getByText('1 CNY = 200 KRW · Jan 31, 2026 · your rate')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Exchange rates' }).getAttribute('href')).toBe('/rates')
})

it('every total names its rates', async () => {
  const apiRate = rate('CNY', 'KRW', '200', '2026-01-31', 'exchange_rate_api')
  start({
    '2026-01': {
      currencies: [flow(1000000), cnyFlow],
      converted: { opening: krw(0), accounts_added: krw(0), inflow: krw(0), outflow: krw(0), net: krw(0), fx_effect: krw(0), closing: krw(0), rates: [apiRate] },
    },
  })
  renderAt('/reports?month=2026-01')
  expect(await screen.findByText('1 CNY = 200 KRW · Jan 31, 2026 · Exchange Rate API')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Rates By Exchange Rate API' }).getAttribute('href')).toBe('https://www.exchangerate-api.com')

  // User-only rates do not show the provider link.
  startNetWorth({
    '2026-01-31': {
      currencies: [endOfJanuary, cnySheet],
      converted: { assets: krw(10), liabilities: krw(0), net_worth: krw(10), rates: [rate('CNY', 'KRW', '200', '2026-01-31', 'user')] },
    },
  })
  const { unmount } = await import('@testing-library/react').then((m) => ({ unmount: m.cleanup }))
  unmount()
  renderAt('/reports/net-worth?on=2026-01-31')
  expect(await screen.findByText('1 CNY = 200 KRW · Jan 31, 2026 · your rate')).toBeTruthy()
  expect(screen.queryByRole('link', { name: 'Rates By Exchange Rate API' })).toBeNull()

  unmount()
  startSpending({
    [DECEMBER]: { currencies: [cnySpent(1000)], converted: { total: krw(2000), rates: [rate('CNY', 'KRW', '200', '2026-12-23', 'exchange_rate_api')] } },
  })
  renderAt('/reports/spending')
  expect(await screen.findByText('1 CNY = 200 KRW · Dec 23, 2026 · Exchange Rate API')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Rates By Exchange Rate API' })).toBeTruthy()

  unmount()
  startNetWorth({
    '2026-01-31': { currencies: [endOfJanuary, cnySheet], converted: { assets: krw(10), liabilities: krw(0), net_worth: krw(10), rates: [apiRate] } },
  })
  renderAt('/reports/net-worth?on=2026-01-31')
  expect(await screen.findByText('1 CNY = 200 KRW · Jan 31, 2026 · Exchange Rate API')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Rates By Exchange Rate API' })).toBeTruthy()
})

it('a later rate says so', async () => {
  const futureRate = rate('CNY', 'KRW', '200', '2026-12-23', 'exchange_rate_api')
  const { cleanup } = await import('@testing-library/react')

  start({
    '2026-01': {
      currencies: [flow(1000000), cnyFlow],
      converted: { opening: krw(0), accounts_added: krw(0), inflow: krw(0), outflow: krw(0), net: krw(0), fx_effect: krw(0), closing: krw(0), rates: [futureRate] },
    },
  })
  renderAt('/reports?month=2026-01')
  expect(await screen.findByText('Rates used · there is no earlier rate')).toBeTruthy()
  expect(screen.getByText('1 CNY = 200 KRW · Dec 23, 2026 · Exchange Rate API · there is no earlier rate')).toBeTruthy()

  cleanup()
  startSpending({
    '2026-11-01..2026-11-30': { currencies: [cnySpent(1000)], converted: { total: krw(2000), rates: [futureRate] } },
  })
  renderAt('/reports/spending?month=2026-11')
  expect(await screen.findByText('Rates used · there is no earlier rate')).toBeTruthy()
  expect(screen.getByText('1 CNY = 200 KRW · Dec 23, 2026 · Exchange Rate API · there is no earlier rate')).toBeTruthy()

  cleanup()
  startNetWorth({
    '2026-01-31': { currencies: [endOfJanuary, cnySheet], converted: { assets: krw(10), liabilities: krw(0), net_worth: krw(10), rates: [futureRate] } },
  })
  renderAt('/reports/net-worth?on=2026-01-31')
  expect(await screen.findByText('Rates used · there is no earlier rate')).toBeTruthy()
  expect(screen.getByText('1 CNY = 200 KRW · Dec 23, 2026 · Exchange Rate API · there is no earlier rate')).toBeTruthy()
})

it('one currency has no converted total', async () => {
  const { cleanup } = await import('@testing-library/react')
  start({ '2026-01': [january] })
  renderAt('/reports?month=2026-01')
  await screen.findByRole('table')
  expect(screen.queryByText('Total in KRW')).toBeNull()
  expect(screen.queryByText('There is no exchange rate yet')).toBeNull()

  cleanup()
  startSpending({ [DECEMBER]: [spent([['rent', 100]])] })
  renderAt('/reports/spending')
  await item('Rent')
  expect(screen.queryByText('Total in KRW')).toBeNull()
  expect(screen.queryByText('There is no exchange rate yet')).toBeNull()

  cleanup()
  startNetWorth({ '2026-01-31': [endOfJanuary] })
  renderAt('/reports/net-worth?on=2026-01-31')
  await screen.findByRole('table')
  expect(screen.queryByText('Total in KRW')).toBeNull()
  expect(screen.queryByText('There is no exchange rate yet')).toBeNull()
})

it('no rate yet', async () => {
  const { cleanup } = await import('@testing-library/react')
  start({ '2026-01': { currencies: [flow(1000000), cnyFlow], converted: null } })
  renderAt('/reports?month=2026-01')
  expect(await screen.findByText('There is no exchange rate yet')).toBeTruthy()
  expect(screen.getByRole('heading', { name: 'Total in KRW' })).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Exchange rates' }).getAttribute('href')).toBe('/rates')
  expect(screen.getByRole('table', { name: 'CNY' })).toBeTruthy()

  cleanup()
  startSpending({ [DECEMBER]: { currencies: [cnySpent(1000)], converted: null } })
  renderAt('/reports/spending')
  expect(await screen.findByText('There is no exchange rate yet')).toBeTruthy()
  expect(screen.getByRole('heading', { name: 'CNY' })).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Exchange rates' }).getAttribute('href')).toBe('/rates')

  cleanup()
  startNetWorth({ '2026-01-31': { currencies: [endOfJanuary, cnySheet], converted: null } })
  renderAt('/reports/net-worth?on=2026-01-31')
  expect(await screen.findByText('There is no exchange rate yet')).toBeTruthy()
  expect(screen.getByRole('table', { name: 'CNY · Jan 31, 2026' })).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Exchange rates' }).getAttribute('href')).toBe('/rates')
})

it('a month without a rate shows a dash', async () => {
  start({
    '2026-01': {
      currencies: [flow(1000000), cnyFlow],
      converted: {
        opening: krw(1380000),
        accounts_added: krw(0),
        inflow: krw(0),
        outflow: krw(2000),
        net: krw(-2000),
        fx_effect: krw(10000),
        closing: krw(1388000),
        rates: [rate('CNY', 'KRW', '200', '2026-01-31')],
      },
    },
  })
  renderAt('/reports?month=2026-01')
  const table = (await screen.findAllByRole('table'))[0]
  const row = (name: string) => within(within(table).getByRole('rowheader', { name }).closest('tr')!).getAllByRole('cell').map((td) => td.textContent)
  expect(row('Opening cash')).toEqual(['–', '–', '–', '–', '–', '₩1,380,000'])
  expect(row('Closing cash')).toEqual(['–', '–', '–', '–', '–', '₩1,388,000'])
  expect(row('Effect of exchange rates')).toEqual(['–', '–', '–', '–', '–', '+₩10,000'])
  expect(screen.getByText('1 CNY = 200 KRW · Jan 31, 2026 · your rate')).toBeTruthy()
})

it('changing base currency reloads converted totals', async () => {
  let profile = { ...me }
  serve({
    'GET /api/v1/me': () => json(200, profile),
    'PATCH /api/v1/me': (body) => {
      profile = { ...profile, ...(body as object) }
      return json(200, profile)
    },
    [BALANCE_SHEET]: () =>
      json(200, {
        currencies: [endOfJanuary, cnySheet],
        converted:
          profile.base_currency === 'CNY'
            ? {
                assets: { amount_minor: 694000, currency: 'CNY' },
                liabilities: { amount_minor: 5000, currency: 'CNY' },
                net_worth: { amount_minor: 689000, currency: 'CNY' },
                rates: [rate('CNY', 'KRW', '200', '2026-01-31')],
              }
            : {
                assets: krw(1388000),
                liabilities: krw(10000),
                net_worth: krw(1378000),
                rates: [rate('CNY', 'KRW', '200', '2026-01-31')],
              },
      }),
  })
  renderAt('/reports/net-worth?on=2026-01-31')
  expect(await screen.findByRole('heading', { name: 'Total in KRW' })).toBeTruthy()
  expect(screen.getByText('₩1,388,000')).toBeTruthy()

  fireEvent.click(screen.getByRole('link', { name: 'Settings' }))
  await screen.findByRole('button', { name: 'Save' })
  type('Base currency', 'CNY')
  click('Save')
  await screen.findByText('Saved')

  fireEvent.click(within(screen.getByRole('navigation', { name: 'Main menu' })).getByRole('link', { name: 'Reports' }))
  fireEvent.click(await screen.findByRole('link', { name: 'Net worth' }))
  expect(await screen.findByRole('heading', { name: 'Total in CNY' })).toBeTruthy()
  expect(await screen.findByText('CN¥6,940.00')).toBeTruthy()
  expect(screen.queryByText('₩1,388,000')).toBeNull()
})

it('base currency this month and missing rate in compared month', async () => {
  startSpending({
    [DECEMBER]: { currencies: [spent([['rent', 100]])], converted: null },
    '2026-11-01..2026-11-23': { currencies: [cnySpent(1000)], converted: null },
  })
  renderAt('/reports/spending')
  expect(await screen.findByRole('heading', { name: 'Total in KRW' })).toBeTruthy()
  expect(screen.getByText('There is no exchange rate yet')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Exchange rates' }).getAttribute('href')).toBe('/rates')
})

it('cash flow dashboard renders the 6-month chart alongside the table', async () => {
  start({ '2026-01': [january] })
  renderAt('/reports?month=2026-01')
  expect(await screen.findByRole('img', { name: /6-month cash flow in KRW/ })).toBeTruthy()
  expect(screen.getByRole('table', { name: 'KRW' })).toBeTruthy()
})

it('spending dashboard renders the breakdown donut alongside category bars', async () => {
  startSpending({ [DECEMBER]: [spent([['rent', 800], ['food', 200]])] })
  renderAt('/reports/spending')
  expect(await screen.findByRole('img', { name: /Spending breakdown in KRW/ })).toBeTruthy()
  expect(await item('Rent')).toBeTruthy()
})

it('spending percentages use positive category sum when a category is negative', async () => {
  startSpending(
    { [DECEMBER]: [spent([['food', 100000], ['rent', 100000], ['own1', -100000]])] },
    { 'GET /api/v1/categories': () => json(200, categories) },
  )
  renderAt('/reports/spending')
  expect(await screen.findByText(totalLine('Dec 1, 2026 – Dec 23, 2026: ₩100,000'))).toBeTruthy()
  expect(within(await item('Food')).getByText('50%')).toBeTruthy()
  expect(within(await item('Rent')).getByText('50%')).toBeTruthy()
  expect(within(screen.getByRole('img', { name: /Spending breakdown in KRW/ })).getByText('50%')).toBeTruthy()
})
