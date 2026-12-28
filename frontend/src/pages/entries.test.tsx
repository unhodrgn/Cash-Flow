import { account, bodies, calls, click, entry, failure, json, me, person, picked, renderAt, serve, type } from '@/test/app'
import { cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { components } from '@/lib/api/schema'

type Entry = components['schemas']['EntryView']

const LIST = 'GET /api/v1/entries'
const TO_CONFIRM = 'GET /api/v1/entries/to-confirm'
const PUT = 'PUT /api/v1/entries/lunch'
const VOID = 'POST /api/v1/entries/lunch/void'

const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })
const offline = () => Promise.reject(new TypeError('offline'))
const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement
const options = (label: string) => [...(screen.getByLabelText(label) as unknown as HTMLSelectElement).options].map((o) => o.text)
const category = (key: string, over: object = {}) => ({ key, kind: 'expense', name: null, parent_key: null, archived: false, ...over })
const post = (account_id: string, amount_minor: number, category_key?: string) => ({ account_id, category_key, amount: krw(amount_minor) })

const lunch = (over: Partial<Entry> = {}) => entry({ type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'food', amount: krw(9500) }, { id: 'lunch', description: 'Lunch', postings: [post('a1', -9500), post('x', 9500, 'food')], ...over })
const unsorted = lunch({ status: 'to_confirm', postings: [post('a1', -9500), post('x', 9500, 'uncategorised')], event: { type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'uncategorised', amount: krw(9500) } })
const refund = entry({ type: 'refund', to: 'a1', amount: krw(500), refund_of: 'lunch', category: null, others: [] }, { id: 'back', occurred_on: '2026-12-21', refund_of: 'lunch', postings: [post('a1', 500), post('x', -500, 'food')] })

/** A server that keeps its entries; `query` answers the filters a test needs. */
function handlers(entries: Entry[], query = (all: Entry[], params: URLSearchParams) => all.filter((e) =>
  (!params.has('status') || e.status === 'to_confirm') && (!params.has('refund_of') || e.refund_of === params.get('refund_of')))) {
  const db = { entries, accounts: [account(), account({ id: 'a2', name: 'Pocket', kind: 'cash' })], people: [person(), person({ id: 'p2', name: 'Huy' })] }
  const open = () => db.entries.filter((e) => e.status !== 'void')
  const replace = (id: string, change: (e: Entry) => Entry) => {
    db.entries = db.entries.map((e) => (e.id === id ? change(e) : e))
    return json(200, db.entries.find((e) => e.id === id))
  }
  return {
    db,
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, db.accounts),
    'GET /api/v1/counterparties': () => json(200, db.people),
    'GET /api/v1/categories': () => json(200, [category('food'), category('rent'), category('gym', { archived: true }), category('uncategorised'), category('salary', { kind: 'income' })]),
    [LIST]: (_: unknown, req: Request): Response | Promise<Response> => json(200, { items: query(open(), new URL(req.url).searchParams) }),
    [TO_CONFIRM]: () => {
      const items = open().filter((e) => e.status === 'to_confirm')
      return json(200, { count: items.length, amounts: items.length ? [krw(9500 * items.length)] : [] })
    },
    ...Object.fromEntries(entries.map((e) => [`GET /api/v1/entries/${e.id}`, () => json(200, db.entries.find((x) => x.id === e.id))])),
    [PUT]: (body: unknown): Response | Promise<Response> => {
      const { description, occurred_on, ...event } = body as Entry & { category?: string }
      return replace('lunch', (e) => ({ ...e, description, occurred_on, status: event.category ? 'confirmed' : 'to_confirm', type: event.type, event: event as unknown as Entry['event'] }))
    },
    [VOID]: (): Response | Promise<Response> => replace('lunch', (e) => ({ ...e, status: 'void' })),
  }
}
const start = (h: ReturnType<typeof handlers>) => {
  const { db, ...routes } = h
  serve(routes)
  return db
}
const row = async (name: RegExp) => (await screen.findByRole('link', { name })).closest('li')!

afterEach(() => void vi.restoreAllMocks())

it('lists and loads more', async () => {
  const older = entry({ type: 'income', to: 'a1', source: 'salary', amount: krw(1000) }, { id: 'pay', occurred_on: '2026-12-01', postings: [post('a1', 1000), post('s', -1000, 'salary')] })
  const h = handlers([lunch(), older])
  start({ ...h, [LIST]: (_, req) => json(200, new URL(req.url).searchParams.get('cursor') === 'lunch' ? { items: [older] } : { items: [lunch()], next: 'lunch' }) })
  renderAt('/')
  fireEvent.click(await within(await screen.findByRole('navigation')).findByRole('link', { name: 'Entries' }))
  await screen.findByRole('heading', { name: 'Entries' })
  expect((await row(/Lunch/)).textContent).toBe('LunchFood-₩9,500')
  expect(screen.getByRole('heading', { name: 'Dec 20, 2026' })).toBeTruthy()
  click('Load more')
  expect((await row(/Income/)).textContent).toBe('IncomeSalary+₩1,000')
  expect(screen.getByRole('heading', { name: 'Dec 1, 2026' })).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Load more' })).toBeNull()
})

it('entries of one day stand under one date, and an empty list says so', async () => {
  start(handlers([lunch(), { ...lunch(), id: 'tea', description: 'Tea' }]))
  renderAt('/entries')
  await row(/Tea/)
  expect(screen.getAllByRole('heading', { name: 'Dec 20, 2026' })).toHaveLength(1)
  fireEvent.click(screen.getByRole('link', { name: 'To confirm' }))
  expect(await screen.findByText('No entries')).toBeTruthy()
})

it('a list that does not load is an error, not an empty list', async () => {
  start({ ...handlers([]), [LIST]: () => failure(500, 'internal') })
  renderAt('/entries')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  expect(screen.queryByText('No entries')).toBeNull()
})

async function openLunch(h = handlers([lunch()])) {
  const db = start(h)
  renderAt('/entries/lunch')
  await screen.findByRole('button', { name: 'Save' })
  return db
}

it('edit sends the whole entry', async () => {
  await openLunch()
  expect(field('Amount').value).toBe('9500')
  expect(picked('Category')).toEqual(['Food'])
  type('Amount', '9,000')
  click('Save')
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(bodies(PUT)).toEqual([{ type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'food', amount: krw(9000), description: 'Lunch', occurred_on: '2026-12-20' }])
  // It stays there to be read.
  expect(field('Amount').value).toBe('9,000')
})

it('an edit can change the type', async () => {
  await openLunch()
  click('Transfer')
  type('To', 'a2')
  click('Save')
  await screen.findByText('Saved')
  expect(bodies(PUT)).toMatchObject([{ type: 'transfer', from: 'a1', to: 'a2', amount: krw(9500) }])
})

it('an entry that becomes a purchase says that it was saved', async () => {
  const h = handlers([entry({ type: 'lend', from: 'a1', counterparty_id: 'p1', amount: krw(5) }, { id: 'lunch' })])
  const { [LIST]: list } = h
  await openLunch({ ...h, [LIST]: async (body, req) => (await new Promise((resolve) => setTimeout(resolve, 20)), list(body, req)) })
  click('Expense')
  click('Save')
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(await screen.findByRole('link', { name: 'Record a refund' })).toBeTruthy()
})

it('an entry gets its account back after a look at another type', async () => {
  const h = handlers([lunch({ event: { type: 'expense', from: 'card', paid_by: null, forgiven: null, category: 'food', amount: krw(9500) } }), { ...lunch(), id: 'other' }])
  h.db.accounts.push(account({ id: 'card', name: 'Visa', kind: 'credit_card' }))
  await openLunch(h)
  click('Transfer')
  expect(field('From').value).toBe('a1')
  click('Expense')
  expect(field('Paid from').value).toBe('card')
})

it('an entry is no purchase of its own refund', async () => {
  await openLunch(handlers([lunch(), { ...lunch(), id: 'other', description: 'Dinner' }]))
  type('Other kinds', 'refund')
  expect(options('Purchase').join()).toContain('Dinner')
  expect(options('Purchase').join()).not.toContain('Lunch')
})

it('a refund whose purchase does not load is not saved without it', async () => {
  let down = true
  const bill = lunch({ type: 'shared_expense', event: { type: 'shared_expense', from: 'a1', category: 'food', amount: krw(9500), others: [{ counterparty_id: 'p1', amount: krw(5000) }] } })
  const back = { ...refund, event: { ...refund.event!, others: [{ counterparty_id: 'p1', amount: krw(200) }] } as Entry['event'] }
  const h = handlers([bill, back])
  const PUT_BACK = 'PUT /api/v1/entries/back'
  start({ ...h, [LIST]: () => json(200, { items: [] }), 'GET /api/v1/entries/lunch': () => (down ? offline() : json(200, bill)), [PUT_BACK]: () => json(200, back) } as never)
  renderAt('/entries/back')
  await screen.findByRole('button', { name: 'Save' })
  const missing = "Couldn't load the purchase of this refund"
  expect(options('Purchase')).toEqual([missing, 'None'])
  expect(field('Purchase').value).toBe('lunch')
  click('Save')
  expect(screen.getByRole('alert').textContent).toBe(missing)
  expect(calls()).not.toContain(PUT_BACK)
  // Save tries to load it again.
  down = false
  click('Save')
  await waitFor(() => expect(field('Part of friend 1').value).toBe('200'))
  click('Save')
  await screen.findByText('Saved')
  expect(bodies(PUT_BACK)).toMatchObject([{ refund_of: 'lunch', others: [{ counterparty_id: 'p1', amount: krw(200) }] }])
})

it('a refund can be parted from a purchase that does not load', async () => {
  const PUT_BACK = 'PUT /api/v1/entries/back'
  start({ ...handlers([refund]), 'GET /api/v1/entries/lunch': offline, [PUT_BACK]: () => json(200, refund) } as never)
  renderAt('/entries/back')
  await screen.findByRole('button', { name: 'Save' })
  type('Purchase', '')
  click('Save')
  await screen.findByText('Saved')
  expect(bodies(PUT_BACK)).toMatchObject([{ refund_of: null, category: 'uncategorised' }])
})

it('an entry keeps its own archived category, and gets no suggestion instead of an empty one', async () => {
  const gym = lunch({ event: { type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'gym', amount: krw(1) } })
  await openLunch(handlers([gym]))
  expect(picked('Category')).toEqual(['categories.gym'])
  click('Save')
  await screen.findByText('Saved')
  expect(bodies(PUT)).toMatchObject([{ category: 'gym' }])
})

it('no category is suggested for an entry that was left to confirm', async () => {
  await openLunch(handlers([unsorted, { ...lunch(), id: 'other' }]))
  expect(picked('Category')).toEqual([])
})

it('every screen refreshes after a save', async () => {
  const h = handlers([lunch()])
  const { [PUT]: put } = h
  await openLunch({ ...h, [PUT]: (body) => {
    h.db.accounts = [account({ balance: krw(100500) })]
    return put(body)
  } })
  type('Amount', '9000')
  click('Save')
  await screen.findByText('Saved')
  fireEvent.click(screen.getByRole('link', { name: 'Accounts' }))
  expect(await screen.findByText('₩100,500')).toBeTruthy()
})

it('delete asks first', async () => {
  const h = handlers([lunch()])
  let refused = true
  await openLunch({ ...h, [VOID]: () => (refused ? failure(409, 'has_refunds') : h[VOID]()) })
  click('Delete')
  expect(screen.getByText(/can't be undone/)).toBeTruthy()
  expect(calls()).not.toContain(VOID)
  click('Cancel')
  expect(calls()).not.toContain(VOID)
  expect(screen.queryByText(/can't be undone/)).toBeNull()

  click('Delete')
  click('Confirm delete')
  expect((await screen.findByRole('alert')).textContent).toBe('This purchase has refunds. Delete them first.')
  refused = false
  await waitFor(() => expect((screen.getByRole('button', { name: 'Delete' }) as HTMLButtonElement).disabled).toBe(false))
  click('Delete')
  click('Confirm delete')
  expect(await screen.findByText('This entry was deleted')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
  fireEvent.click(screen.getByRole('link', { name: 'Entries' }))
  expect(await screen.findByText('No entries')).toBeTruthy()
})

it('a delete whose answer was lost shows as deleted', async () => {
  const h = handlers([lunch()])
  await openLunch({ ...h, [VOID]: () => (h[VOID](), offline()) })
  click('Delete')
  click('Confirm delete')
  expect(await screen.findByText('This entry was deleted')).toBeTruthy()
  expect(screen.queryByRole('alert')).toBeNull()
})

it('home holds the form only', async () => {
  const bill = { id: 'b1', name: 'Rent', amount: krw(1), currency: 'KRW', frequency: 'monthly', next_due_on: '2026-12-22', active: true, due_state: 'overdue' }
  start({ ...handlers([unsorted]), 'GET /api/v1/bills': () => json(200, [bill]) } as never)
  renderAt('/')
  await screen.findByRole('button', { name: 'Save' })
  const main = within(screen.getByRole('main'))
  expect(main.queryAllByRole('link')).toEqual([])
  expect(main.queryByText(/My cash|Lunch|^To confirm|Upcoming bills/)).toBeNull()
  expect(calls()).not.toContain('GET /api/v1/bills')
})

it('the entries page counts what is to confirm, and its list tells the amount', async () => {
  start(handlers([unsorted]))
  renderAt('/entries')
  const tab = await screen.findByRole('link', { name: 'To confirm · 1' })
  expect(screen.queryByText('₩9,500')).toBeNull()
  fireEvent.click(tab)
  expect(await screen.findByText('₩9,500')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'To confirm · 1' }).getAttribute('aria-current')).toBe('page')
  expect(screen.getByRole('link', { name: 'All' }).getAttribute('aria-current')).toBeNull()
  expect(await row(/Lunch/)).toBeTruthy()
})

it('pick a category from the list', async () => {
  start(handlers([unsorted]))
  renderAt('/entries?status=to_confirm')
  const picker = within(await row(/Lunch/)).getByLabelText('Category') as HTMLSelectElement
  expect([...picker.options].map((o) => o.text)).toEqual(['Choose…', 'Food', 'Rent'])
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
  // An arrow key goes through the choices one by one; only Save takes one.
  fireEvent.change(picker, { target: { value: 'food' } })
  fireEvent.change(picker, { target: { value: 'rent' } })
  expect(calls()).not.toContain(PUT)
  const save = screen.getByRole('button', { name: 'Save' })
  save.focus()
  fireEvent.click(save)
  expect(await screen.findByText('No entries')).toBeTruthy()
  expect(bodies(PUT)).toEqual([{ ...unsorted.event, category: 'rent', description: 'Lunch', occurred_on: '2026-12-20' }])
  // The row went away with the focus.
  expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'Entries' }))
  // Nothing is left to count.
  expect(screen.getByRole('link', { name: 'To confirm' })).toBeTruthy()
})

it('a refused category says why in its row', async () => {
  start({ ...handlers([unsorted]), [PUT]: () => failure(409, 'archived') })
  renderAt('/entries?status=to_confirm')
  const li = await row(/Lunch/)
  fireEvent.change(within(li).getByLabelText('Category'), { target: { value: 'rent' } })
  click('Save')
  expect((await within(li).findByRole('alert')).textContent).toMatch(/archived account or person/)
  expect((within(li).getByLabelText('Category') as HTMLSelectElement).value).toBe('rent')
})

it('linked refund has no picker', async () => {
  start(handlers([{ ...refund, status: 'to_confirm' }, unsorted]))
  renderAt('/entries?status=to_confirm')
  const li = await row(/^Refund/)
  expect(within(li).queryByLabelText('Category')).toBeNull()
  expect(within(li).getByRole('link', { name: 'Its category follows the purchase' }).getAttribute('href')).toBe('/entries/lunch')
})

it('a purchase shows its refunds, keeps its type and leads to a new one', async () => {
  await openLunch(handlers([lunch(), refund]))
  const refunds = await screen.findByRole('region', { name: 'Refunds' })
  expect(within(refunds).getByRole('link', { name: /Refund/ }).getAttribute('href')).toBe('/entries/back')
  expect(screen.queryByRole('button', { name: 'Income' })).toBeNull()
  expect(screen.queryByLabelText('Other kinds')).toBeNull()
  fireEvent.click(screen.getByRole('link', { name: 'Record a refund' }))
  await screen.findByRole('heading', { name: 'New entry' })
  await waitFor(() => expect(field('Purchase').value).toBe('lunch'))
})

it('a refund leads to its purchase and does not count itself against the price', async () => {
  const whole = { ...refund, event: { ...refund.event!, amount: krw(9500) } as Entry['event'] }
  start(handlers([whole, lunch()]))
  renderAt('/entries/back')
  await screen.findByRole('button', { name: 'Save' })
  expect(screen.getByRole('link', { name: 'Purchase: Lunch' }).getAttribute('href')).toBe('/entries/lunch')
  await new Promise((r) => setTimeout(r, 30))
  expect(screen.queryByText(/more than the price/)).toBeNull()
  type('Amount', '9501')
  expect(await screen.findByText(/more than the price/)).toBeTruthy()
})

it("a person's opening balance can only stay one", async () => {
  const opening = entry({ type: 'opening_balance', counterparty_id: 'p1', direction: 'owed_by_me', amount: krw(700) }, { id: 'lunch' })
  await openLunch(handlers([opening]))
  expect(screen.getByRole('heading', { name: 'Opening balance' })).toBeTruthy()
  expect(field('Direction').value).toBe('owed_by_me')
  expect(screen.queryByRole('button', { name: 'Expense' })).toBeNull()
})

it('an adjustment that became an expense can go back', async () => {
  await openLunch(handlers([entry({ type: 'adjustment', account: 'a1', amount: krw(-700) }, { id: 'lunch', description: 'Lost' })]))
  expect(field('Amount').value).toBe('-700')
  click('Expense')
  expect(options('Other kinds')).toContain('Balance adjustment')
})

it('opening balance links to its account', async () => {
  const opening: Entry = { ...lunch(), id: 'open', type: 'opening_balance', description: '', event: null, postings: [post('eq', -30000, 'opening_balance'), post('a1', 30000)] }
  start(handlers([opening]))
  renderAt('/entries')
  const li = await row(/Opening balance/)
  expect(li.textContent).toBe('Opening balanceShinhan+₩30,000')
  fireEvent.click(within(li).getByRole('link'))
  expect(await screen.findByText("Change the opening balance on the account's page")).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Shinhan' }).getAttribute('href')).toBe('/accounts/a1')
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
  expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull()
})

it('archived account makes the entry read-only', async () => {
  const h = handlers([lunch()])
  h.db.accounts = [account({ archived: true })]
  start(h)
  renderAt('/entries/lunch')
  expect(await screen.findByText('This uses an archived account or person. Unarchive it first.')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Shinhan' }).getAttribute('href')).toBe('/accounts/a1')
  expect(screen.getByText('-₩9,500')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
  expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull()
})

it('archived person makes the entry read-only', async () => {
  const h = handlers([entry({ type: 'lend', from: 'a1', counterparty_id: 'p1', amount: krw(5) }, { id: 'lunch' })])
  h.db.people = [person({ archived: true })]
  start(h)
  renderAt('/entries/lunch')
  expect((await screen.findByRole('link', { name: 'Lan' })).getAttribute('href')).toBe('/people/p1')
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
})

it('an unknown entry is a page not found, one that does not load is an error', async () => {
  start({ ...handlers([]), 'GET /api/v1/entries/bad': () => failure(500, 'internal') } as never)
  renderAt('/entries/none')
  expect(await screen.findByRole('heading', { name: 'Page not found' })).toBeTruthy()
  renderAt('/entries/bad')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
})

it.each(['accounts', 'counterparties'])('an entry whose %s do not load is an error, not an empty page', async (list) => {
  start({ ...handlers([lunch()]), [`GET /api/v1/${list}`]: offline })
  renderAt('/entries/lunch')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
})

it('a list waits for its names without an error', async () => {
  let answer: (names: Response) => void
  start({ ...handlers([unsorted]), 'GET /api/v1/categories': () => new Promise<Response>((resolve) => (answer = resolve)) } as never)
  renderAt('/entries')
  await waitFor(() => expect(calls()).toContain(LIST))
  await new Promise((resolve) => setTimeout(resolve, 50))
  expect(screen.queryByRole('alert')).toBeNull()
  answer!(json(200, [category('uncategorised')]))
  // The mark says it already; the category does not repeat it.
  expect((await row(/Lunch/)).textContent).toBe('LunchTo confirm-₩9,500')
})

it('a delete shows even if the reload after it fails', async () => {
  const h = handlers([lunch()])
  start({ ...h, 'GET /api/v1/entries/lunch': () => (h.db.entries[0].status === 'void' ? offline() : json(200, h.db.entries[0])) } as never)
  renderAt('/entries/lunch')
  fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
  fireEvent.click(screen.getByRole('button', { name: 'Confirm delete' }))
  expect(await screen.findByText('This entry was deleted')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
})

it.each([
  ['/accounts/a1', 'account_id=a1'],
  ['/people/p1', 'counterparty_id=p1'],
])('%s asks for its own entries', async (path, query) => {
  const asked: string[] = []
  start(handlers([lunch()], (all, params) => (asked.push(params.toString()), all)))
  renderAt(path)
  await row(/Lunch/)
  expect(asked).toEqual([query])
})

it('a new entry says where it is', async () => {
  start({ ...handlers([]), 'POST /api/v1/entries': () => json(201, lunch()) } as never)
  renderAt('/')
  await screen.findByRole('button', { name: 'Save' })
  type('Amount', '9500')
  click('Save')
  await screen.findByText('Saved: Lunch · ₩9,500')
  expect(screen.getByRole('link', { name: 'Open' }).getAttribute('href')).toBe('/entries/lunch')
})

it('report filter shows the counted part', async () => {
  const bill = entry({ type: 'shared_expense', from: 'a1', category: 'food', amount: krw(60000), others: [{ counterparty_id: 'p1', amount: krw(30000) }] }, { id: 'bill', description: 'Dinner', postings: [post('a1', -60000), post('x', 30000, 'food'), post('r', 30000)], counted: krw(-30000) })
  let asked = ''
  const h = handlers([bill])
  start({ ...h, [LIST]: (_, req) => {
    asked = new URL(req.url).search
    return json(200, { items: [bill] })
  } })
  const query = '?cash_row=expense&category=food&currency=KRW&from=2026-12-01&to=2026-12-31'
  renderAt(`/entries${query}`)
  expect((await row(/Dinner/)).textContent).toBe('DinnerFood · Lan-₩30,000')
  expect(Object.fromEntries(new URLSearchParams(asked))).toEqual(Object.fromEntries(new URLSearchParams(query)))
  expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Paid expenses · Food · KRW · Dec 1, 2026 – Dec 31, 2026')
  expect(screen.queryByRole('link', { name: /^To confirm/ })).toBeNull()
  expect(screen.getByRole('link', { name: 'All entries' }).getAttribute('href')).toBe('/entries')
})

it('a list of a category alone counts spending above 0', async () => {
  start({ ...handlers([]), [LIST]: () => json(200, { items: [lunch({ counted: krw(9500) }), { ...refund, counted: krw(-500) }] }) })
  renderAt('/entries?category=food&currency=KRW&from=2026-12-01&to=2026-12-31')
  expect((await row(/Lunch/)).textContent).toBe('LunchFood₩9,500')
  expect((await row(/Refund/)).textContent).toBe('RefundFood-₩500')
  expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Food · KRW · Dec 1, 2026 – Dec 31, 2026')
})

it.each(['cash_row=bogus&currency=KRW&from=2026-12-01&to=2026-12-31', 'cash_row=lent&currency=KRW&from=soon&to=2026-12-31', 'cash_row=lent&currency=KRW&from=2026-02-01&to=2026-02-30', 'category=food&from=2026-12-01&to=2026-12-31'])('an address that is no report figure shows all entries: %s', async (query) => {
  start(handlers([lunch()]))
  renderAt(`/entries?${query}`)
  await row(/Lunch/)
  expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Entries')
  expect(screen.getByRole('link', { name: 'To confirm' })).toBeTruthy()
})

it('leads to the form for a new entry, but not from the entries behind a figure', async () => {
  start(handlers([lunch()]))
  renderAt('/entries')
  expect((await screen.findByRole('link', { name: 'New entry' })).getAttribute('href')).toBe('/entries/new')
  cleanup()
  renderAt('/entries?category=food&currency=KRW&from=2026-12-01&to=2026-12-31')
  await screen.findByRole('link', { name: 'All entries' })
  expect(screen.queryByRole('link', { name: 'New entry' })).toBeNull()
})

it('searches entries by description and filters by account, currency, and date range', async () => {
  const seen: string[] = []
  const coffee = lunch({ id: 'coffee', description: 'Morning coffee' })
  const rent = lunch({ id: 'rent', description: 'Monthly rent' })
  const h = handlers([coffee, rent], (all, params) => {
    seen.push(params.toString())
    const q = params.get('q')?.toLowerCase() ?? ''
    return all.filter((e) => !q || e.description.toLowerCase().includes(q))
  })
  start(h)
  renderAt('/entries')
  await row(/Morning coffee/)
  expect(await row(/Monthly rent/)).toBeTruthy()

  // Search debounces and sends `q`.
  const search = screen.getByRole('searchbox', { name: 'Search entries' })
  fireEvent.change(search, { target: { value: 'coffee' } })
  await waitFor(() => expect(seen.some((s) => s.includes('q=coffee'))).toBe(true))
  await waitFor(() => expect(screen.queryByRole('link', { name: /Monthly rent/ })).toBeNull())
  expect(await row(/Morning coffee/)).toBeTruthy()

  // Open filters panel and apply account, currency, and date range.
  fireEvent.click(screen.getByRole('button', { name: /Filters/ }))
  fireEvent.change(screen.getByLabelText('Account'), { target: { value: 'a1' } })
  fireEvent.change(screen.getByLabelText('Currency'), { target: { value: 'KRW' } })
  fireEvent.change(screen.getByLabelText('From'), { target: { value: '2026-12-25' } })
  fireEvent.change(screen.getByLabelText('To'), { target: { value: '2026-12-10' } })
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(screen.getByRole('alert').textContent).toBe('Start date must be on or before end date')

  // Fix date range so backend receives valid `from` and `to`.
  fireEvent.change(screen.getByLabelText('From'), { target: { value: '2026-12-01' } })
  await waitFor(() =>
    expect(
      seen.some(
        (s) =>
          s.includes('q=coffee') &&
          s.includes('account_id=a1') &&
          s.includes('currency=KRW') &&
          s.includes('from=2026-12-01') &&
          s.includes('to=2026-12-10'),
      ),
    ).toBe(true),
  )

  // Clearing filters resets query params and restores all entries.
  fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }))
  await waitFor(() => expect((search as HTMLInputElement).value).toBe(''))
  expect(await row(/Monthly rent/)).toBeTruthy()
})
