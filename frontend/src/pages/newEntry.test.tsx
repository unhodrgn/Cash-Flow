import { account, bodies, calls, click, describedBy, entry, failure, idempotencyKeys, json, me, person, pick, picked, renderAt, serve, type } from '@/test/app'
import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { focusManager } from '@tanstack/react-query'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { components } from '@/lib/api/schema'

type Entry = components['schemas']['EntryView']

const ENTRY = 'POST /api/v1/entries'
const PERSON = 'POST /api/v1/counterparties'
const RECENT = 'GET /api/v1/entries'

const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })
const category = (key: string, over: object = {}) => ({ key, kind: 'expense', name: null, parent_key: null, archived: false, ...over })
const offline = () => Promise.reject(new TypeError('offline'))

const accounts = [
  account(),
  account({ id: 'a2', name: 'Pocket', kind: 'cash', balance: krw(5000) }),
  account({ id: 'card', name: 'Shinhan', kind: 'credit_card', is_cash: false, balance: krw(40000) }),
  account({ id: 'usd', name: 'Dollars', currency: 'USD', balance: { amount_minor: 1250, currency: 'USD' } }),
  account({ id: 'old', name: 'Closed', archived: true, currency: 'CNY', balance: { amount_minor: 0, currency: 'CNY' } }),
]
const categories = [
  category('living'),
  category('food', { parent_key: 'living' }),
  category('rent', { archived: true }),
  category('uncategorised'),
  category('salary', { kind: 'income' }),
]
const saveAs = (over: Partial<Entry> = {}) => (body: unknown) => {
  const { description, occurred_on, ...event } = body as Entry & NonNullable<Entry['event']>
  return json(201, entry(event as NonNullable<Entry['event']>, { description, occurred_on, ...over }))
}

const handlers = (recent: Entry[] = []) => ({
  'GET /api/v1/me': () => json(200, me),
  'GET /api/v1/accounts': () => json(200, accounts),
  'GET /api/v1/counterparties': () => json(200, [person(), person({ id: 'p2', name: 'Huy' }), person({ id: 'p3', name: 'Old friend', archived: true })]),
  'GET /api/v1/categories': () => json(200, categories),
  [RECENT]: () => json(200, { items: recent }),
  [ENTRY]: saveAs(),
})

const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement
const options = (label: string) => [...(screen.getByLabelText(label) as unknown as HTMLSelectElement).options].map((o) => o.text)
const names = (group: string) => within(screen.getByRole('group', { name: group })).getAllByRole('button').map((b) => b.textContent)
/** The error of the friends' parts, linked to their group. */
const friendsError = () => document.getElementById(screen.getByRole('group', { name: 'Friends' }).getAttribute('aria-describedby') ?? '')?.textContent
const open = async (path = '/') => {
  renderAt(path)
  await screen.findByRole('button', { name: 'Save' })
}

beforeEach(() => void vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-22T15:30:00Z') }))
afterEach(() => void vi.useRealTimers())

it('lunch in three inputs', async () => {
  serve(handlers())
  await open()
  expect(field('Date').value).toBe('2026-12-23')
  expect(picked('Category')).toEqual([])
  expect(describedBy('Category')).toEqual(['None chosen: the entry goes to “To confirm”.'])
  type('Amount', '9.500')
  type('Description', 'Lunch')
  click('Save')
  const status = await screen.findByText('Saved: Lunch · ₩9,500')
  expect(status.getAttribute('role')).toBe('status')
  expect(bodies(ENTRY)).toEqual([
    { type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: null, amount: krw(9500), description: 'Lunch', occurred_on: '2026-12-23' },
  ])
  expect(field('Amount').value).toBe('')
  expect(field('Description').value).toBe('')
})

it('after a save the date and the account stay, the rest is empty', async () => {
  serve(handlers())
  await open()
  click('Income')
  type('Amount', '1')
  type('To', 'a2')
  pick('Source', 'Salary')
  type('Date', '2026-12-20')
  click('Save')
  expect(await screen.findByText('Saved: Income · ₩1')).toBeTruthy()
  expect(bodies(ENTRY)).toEqual([{ type: 'income', to: 'a2', source: 'salary', amount: krw(1), description: '', occurred_on: '2026-12-20' }])
  expect(screen.getByRole('button', { name: 'Expense' }).getAttribute('aria-pressed')).toBe('true')
  expect(field('Paid from').value).toBe('a2')
  expect(field('Date').value).toBe('2026-12-20')
  expect(picked('Category')).toEqual([])
})

it('what is typed during a save stays', async () => {
  let release: (() => void) | undefined
  serve({ ...handlers(), [ENTRY]: (body) => new Promise((r) => (release = () => r(saveAs()(body)))) })
  await open()
  type('Amount', '9500')
  type('Description', 'Lunch')
  click('Save')
  await waitFor(() => expect(release).toBeDefined())
  type('Description', 'Coffee')
  release!()
  await screen.findByText('Saved: Lunch · ₩9,500')
  expect(field('Description').value).toBe('Coffee')
  expect(field('Amount').value).toBe('')
})

it('offers only open accounts and categories that fit', async () => {
  serve(handlers())
  await open()
  expect(options('Paid from')).toEqual(['Choose…', 'Shinhan (KRW · Bank account)', 'Pocket (KRW · Cash)', 'Shinhan (KRW · Credit card)', 'Dollars (USD · Bank account)', 'A friend paid'])
  expect(names('Category')).toEqual(['Living costs', 'Food'])
  type('Paid from', 'card')
  type('Amount', '100')

  click('Transfer')
  // Not from a card; to another account in the same currency.
  expect(field('From').value).toBe('a1')
  expect(options('From')).not.toContain('Shinhan (KRW · Credit card)')
  expect(options('To')).toEqual(['Choose…', 'Pocket (KRW · Cash)'])
  expect(field('Amount').value).toBe('100')

  type('Other kinds', 'exchange')
  expect(field('Amount paid').value).toBe('100')
  expect(options('To')).toEqual(['Choose…', 'Dollars (USD · Bank account)'])
  type('Other kinds', 'deposit_paid')
  expect(options('Deposit')).toEqual(['No matching account'])
})

it('the amount is read in the currency of the account', async () => {
  serve(handlers())
  await open()
  type('Amount', '12.5')
  click('Save')
  expect(describedBy('Amount')).toContain('Invalid')
  type('Paid from', 'usd')
  expect(describedBy('Amount')).toContain('$12.50')
  click('Save')
  await screen.findByText('Saved: Expense · $12.50')
  expect(bodies(ENTRY)).toMatchObject([{ from: 'usd', amount: { amount_minor: 1250, currency: 'USD' } }])
})

it('an account chosen for one type is not sent for a type that cannot use it', async () => {
  serve(handlers())
  await open()
  click('Transfer')
  type('To', 'a2')
  type('From', 'a2')
  // The money cannot go to where it comes from.
  expect(field('To').value).toBe('')
  type('Amount', '1')
  click('Save')
  expect(describedBy('To')).toEqual(['Required'])
  expect(calls()).not.toContain(ENTRY)
})

it('an error of the last type does not stay with the next one', async () => {
  serve(handlers())
  await open()
  click('Save')
  expect(screen.getByRole('alert').textContent).toBe('Please check the highlighted fields')
  click('Income')
  expect(screen.queryByRole('alert')).toBeNull()
  expect(describedBy('Amount')).not.toContain('Required')
})

it('suggests the category last used with the same description', async () => {
  const recent = [
    entry({ type: 'income', to: 'a1', source: 'salary', amount: krw(1) }, { id: 'e2', description: 'Lunch' }),
    entry({ type: 'expense', from: 'a1', category: 'food', amount: krw(1) }, { description: 'Lunch' }),
  ]
  serve(handlers(recent))
  await open()
  type('Description', 'lunch ')
  expect(picked('Category')).toEqual(['Food'])
  pick('Category', 'Food')
  type('Description', 'LUNCH')
  // The user's own choice wins.
  expect(picked('Category')).toEqual([])
  type('Amount', '9500')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ category: null }])
  type('Description', 'lunch')
  expect(picked('Category')).toEqual(['Food'])
  click('Income')
  expect(picked('Source')).toEqual(['Salary'])
})

it('the friends of a bill do not go along to a refund without a purchase', async () => {
  serve(handlers())
  await open('/entries/new?type=shared_expense')
  type('Total', '100')
  type('Friend 1', 'p1')
  type('Part of friend 1', '50')
  type('Other kinds', 'refund')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ type: 'refund', refund_of: null, category: 'uncategorised', others: [] }])
})

it('does not suggest an archived category', async () => {
  serve(handlers([entry({ type: 'expense', from: 'a1', category: 'rent', amount: krw(1) }, { description: 'Room' })]))
  await open()
  type('Description', 'Room')
  expect(picked('Category')).toEqual([])
})

it('an account chosen by hand comes back with a type that can use it', async () => {
  serve(handlers())
  await open()
  type('Paid from', 'card')
  click('Transfer')
  expect(field('From').value).toBe('a1')
  click('Expense')
  expect(field('Paid from').value).toBe('card')
  // One chosen meanwhile counts.
  click('Transfer')
  type('From', 'a2')
  click('Expense')
  expect(field('Paid from').value).toBe('a2')
})

it('a friend paid', async () => {
  serve(handlers())
  await open()
  type('Paid from', 'friend')
  expect(options('Who paid')).toEqual(['Choose…', 'Lan', 'Huy', '+ Add person'])
  type('Who paid', 'p2')
  type('Currency', 'CNY')
  type('Amount', '12.5')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toEqual([
    { type: 'expense', from: null, paid_by: 'p2', forgiven: null, category: null, amount: { amount_minor: 1250, currency: 'CNY' }, description: '', occurred_on: '2026-12-23' },
  ])
})

it('shared bill shows my part', async () => {
  serve(handlers())
  await open()
  type('Other kinds', 'shared_expense')
  type('Total', '60,000')
  type('Friend 1', 'p1')
  type('Part of friend 1', '20000')
  expect(screen.getByText('Your part: ₩40,000')).toBeTruthy()
  click('Add another friend')
  type('Friend 2', 'p2')
  type('Part of friend 2', '10000')
  expect(screen.getByText('Your part: ₩30,000')).toBeTruthy()
  click('Remove friend 1')
  expect(field('Friend 1').value).toBe('p2')
  expect(screen.getByText('Your part: ₩50,000')).toBeTruthy()
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ type: 'shared_expense', amount: krw(60000), others: [{ counterparty_id: 'p2', amount: krw(10000) }] }])
})

it('adds a missing friend in place', async () => {
  const people = [person()]
  serve({
    ...handlers(),
    'GET /api/v1/counterparties': () => json(200, people),
    [PERSON]: () => {
      people.push(person({ id: 'p9', name: 'Mai' }))
      return json(201, people[1])
    },
  })
  await open()
  type('Other kinds', 'lend')
  type('Amount', '1000')
  type('Person', 'new')
  type('Name', 'Mai')
  // This Enter only ends the input of Chinese text: Safari sends it when the composition is over.
  expect(fireEvent.keyDown(field('Name'), { key: 'Enter', keyCode: 229 })).toBe(true)
  // Enter adds the person; it does not save the entry.
  expect(fireEvent.keyDown(field('Name'), { key: 'Enter' })).toBe(false)
  await waitFor(() => expect(field('Person').value).toBe('p9'))
  expect(screen.queryByLabelText('Name')).toBeNull()
  expect(bodies(PERSON)).toEqual([{ name: 'Mai' }])
  expect(calls()).not.toContain(ENTRY)
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ type: 'lend', from: 'a1', counterparty_id: 'p9' }])
})

it('a friend added in place is chosen also when the reload after it fails', async () => {
  let down = false
  serve({
    ...handlers(),
    'GET /api/v1/counterparties': () => (down ? offline() : json(200, [])),
    [PERSON]: () => {
      down = true
      return json(201, person({ id: 'p9', name: 'Mai' }))
    },
  })
  await open('/entries/new?type=lend')
  type('Person', 'new')
  type('Name', 'Mai')
  click('Add person')
  await waitFor(() => expect(field('Person').value).toBe('p9'))
})

it('a friend whose name is in use is told by the name', async () => {
  serve({ ...handlers(), [PERSON]: () => failure(409, 'name_in_use') })
  await open('/entries/new?type=lend')
  type('Person', 'new')
  type('Name', 'Lan')
  click('Add person')
  expect((await screen.findByRole('alert')).textContent).toBe('This name is already in use')
  expect(field('Name').value).toBe('Lan')
})

it('a loan can be repaid with interest', async () => {
  serve({ ...handlers(), 'GET /api/v1/accounts': () => json(200, [...accounts, account({ id: 'loan', name: 'Bank loan', kind: 'loan', is_cash: false })]) })
  await open()
  type('Other kinds', 'repay')
  expect(options('Person or loan')).toEqual(['Choose…', 'Bank loan (KRW · Loan)', 'Lan', 'Huy', '+ Add person'])
  type('Principal', '5000')
  type('Interest', '70')
  type('Person or loan', 'loan')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ type: 'repay', loan: 'loan', counterparty_id: null, principal: krw(5000), interest: krw(70) }])
})

it('form keeps its values after an error', async () => {
  serve({ ...handlers(), [ENTRY]: () => failure(500, 'internal') })
  await open()
  type('Amount', '9500')
  type('Description', 'Lunch')
  pick('Category', 'Food')
  click('Save')
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect([field('Amount').value, field('Description').value, picked('Category')]).toEqual(['9500', 'Lunch', ['Food']])
})

it('retry_after_timeout', async () => {
  const answers = [offline, () => failure(409, 'idempotency_key_reused')]
  serve({ ...handlers(), [ENTRY]: (body) => answers.shift()?.() ?? saveAs()(body) })
  await open()
  const save = async () => {
    await waitFor(() => expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(false))
    click('Save')
  }
  type('Amount', '9500')
  await save()
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  type('Amount', '9600')
  await save()
  await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/^An earlier save already went through/))
  expect(field('Amount').value).toBe('9600')
  await save()
  await screen.findByText('Saved: Expense · ₩9,600')
  const [first, second, third] = idempotencyKeys(ENTRY)
  expect(first).toMatch(/^[0-9a-f]{32}$/)
  expect(second).toBe(first)
  expect(third).not.toBe(first)
})

it('an unchanged retry sends the same save again', async () => {
  let lost = true
  serve({
    ...handlers(),
    [ENTRY]: (body) => {
      if (!lost) return json(200, entry(body as never, { description: 'Lunch' }))
      lost = false
      return offline()
    },
  })
  await open()
  type('Amount', '9500')
  type('Description', 'Lunch')
  click('Save')
  await screen.findByRole('alert')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(false))
  click('Save')
  await screen.findByText('Saved: Lunch · ₩9,500')
  const [first, second] = bodies(ENTRY)
  expect(second).toEqual(first)
  expect(new Set(idempotencyKeys(ENTRY)).size).toBe(1)
})

it('double tap sends one request', async () => {
  serve(handlers())
  await open()
  type('Amount', '9500')
  const save = screen.getByRole('button', { name: 'Save' })
  save.focus()
  fireEvent.click(save)
  expect(save.textContent).toBe('Saving…')
  expect(save.getAttribute('aria-disabled')).toBe('true')
  // Not natively disabled, so the focus stays; neither a tap nor Enter in a field saves again.
  expect(document.activeElement).toBe(save)
  fireEvent.click(save)
  fireEvent.submit(save.closest('form')!)
  await screen.findByText(/^Saved/)
  expect(save.textContent).toBe('Save')
  expect(bodies(ENTRY)).toHaveLength(1)
})

it('a refused save goes to the first wrong field, and a change settles only its own error', async () => {
  serve({ ...handlers(), [ENTRY]: () => failure(422, 'validation', { occurred_on: 'in_future', description: 'too_long' }) })
  await open()
  click('Income')
  click('Save')
  expect(document.activeElement).toBe(field('Amount'))
  type('Amount', '1')
  expect(describedBy('Amount')).not.toContain('Required')
  expect(describedBy('Source')).toEqual(['Required'])
  // The first button stands for its group.
  click('Save')
  expect(document.activeElement).toBe(within(screen.getByRole('group', { name: 'Source' })).getByRole('button', { name: 'Salary' }))
  type('To', 'a2')
  expect(describedBy('Source')).toEqual(['Required'])
  pick('Source', 'Salary')
  expect(screen.queryByRole('alert')).toBeNull()

  // The server's too, in the order of the screen.
  click('Save')
  await waitFor(() => expect(document.activeElement).toBe(field('Description')))
  type('Description', 'Pay')
  expect(field('Description').getAttribute('aria-invalid')).toBeNull()
  expect(describedBy('Date')).toEqual(["The date can't be in the future"])
  type('Date', '2026-12-20')
  expect(screen.queryByRole('alert')).toBeNull()
})

it('the error of an input that goes away with a choice goes too', async () => {
  serve(handlers())
  await open()
  type('Paid from', 'friend')
  click('Save')
  expect(describedBy('Who paid')).toEqual(['Required'])
  type('Paid from', 'a1')
  expect(describedBy('Amount')).toContain('Required')
  type('Amount', '1')
  expect(screen.queryByRole('alert')).toBeNull()
})

const goTo = (name: string) => fireEvent.click(within(screen.getByRole('navigation', { name: 'Main menu' })).getByRole('link', { name }))
const goHome = async () => {
  goTo('Home')
  await screen.findByRole('button', { name: 'Save' })
}

it('an unfinished entry is there on the way back, until it is saved', async () => {
  serve(handlers())
  await open()
  click('Income')
  type('Amount', '9500')
  pick('Source', 'Salary')
  type('Description', 'Pay')
  goTo('People')
  await goHome()
  expect(field('Amount').value).toBe('9500')
  expect(field('Description').value).toBe('Pay')
  expect(picked('Source')).toEqual(['Salary'])
  expect(JSON.stringify({ ...localStorage, ...sessionStorage })).not.toContain('9500')
  click('Save')
  await screen.findByText(/^Saved/)
  goTo('People')
  await goHome()
  expect(field('Amount').value).toBe('')
  expect(picked('Type')).toEqual(['Expense'])
})

it('an address that fills in the form wins over the unfinished entry and leaves it alone', async () => {
  serve(handlers())
  await open()
  type('Amount', '9500')
  goTo('People')
  fireEvent.click(await screen.findByRole('link', { name: /Lan/ }))
  fireEvent.click(await screen.findByRole('link', { name: 'Collect a debt' }))
  await screen.findByRole('button', { name: 'Save' })
  expect(field('Amount').value).toBe('')
  expect(field('Person').value).toBe('p1')
  type('Amount', '77')
  await goHome()
  expect(field('Amount').value).toBe('9500')
})

it('who comes back during a save finds an empty form; a failed one comes back with its key', async () => {
  let answer: ((r: Response) => void) | undefined
  serve({ ...handlers(), [ENTRY]: () => new Promise<Response>((r) => (answer = r)) })
  await open()
  type('Amount', '9500')
  click('Save')
  await waitFor(() => expect(answer).toBeDefined())
  goTo('People')
  await goHome()
  expect(field('Amount').value).toBe('')
  goTo('People')
  answer!(failure(500, 'internal'))
  await waitFor(async () => {
    await goHome()
    const { value } = field('Amount')
    if (!value) goTo('People')
    expect(value).toBe('9500')
  })
  click('Save')
  await waitFor(() => expect(idempotencyKeys(ENTRY)).toHaveLength(2))
  expect(new Set(idempotencyKeys(ENTRY)).size).toBe(1)
})

it.each(['logged out', 'the session ended'])('an unfinished entry is gone once %s', async (how) => {
  let user: typeof me | null = me
  serve({
    ...handlers(),
    'GET /api/v1/me': () => (user ? json(200, user) : failure(401, 'unauthenticated')),
    'POST /api/v1/auth/logout': () => ((user = null), new Response(null, { status: 204 })),
    'POST /api/v1/auth/login': () => json(200, (user = me)),
    [ENTRY]: () => failure(401, 'unauthenticated'),
  })
  await open()
  type('Amount', '9500')
  if (how === 'logged out') {
    fireEvent.click(screen.getByRole('link', { name: 'Settings' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Log out' }))
  } else {
    user = null
    click('Save')
  }
  await screen.findByRole('button', { name: 'Log in' })
  type('Email', 'a@b.co')
  type('Password', 'correct horse')
  click('Log in')
  // The same user: another one has a place of their own.
  await screen.findByRole('button', { name: 'Save' })
  expect(field('Amount').value).toBe('')
})

it('holds the place of the form while its lists load', async () => {
  let release: (() => void) | undefined
  serve({ ...handlers(), 'GET /api/v1/categories': () => new Promise((r) => (release = () => r(json(200, categories)))) })
  renderAt('/')
  await waitFor(() => expect(release).toBeDefined())
  expect(document.querySelector('main [aria-busy=true]')).toBeTruthy()
  release!()
  await screen.findByRole('button', { name: 'Save' })
  expect(document.querySelector('main [aria-busy=true]')).toBeNull()
})

it('server field error is on its field', async () => {
  serve({ ...handlers(), [ENTRY]: () => failure(422, 'validation', { occurred_on: 'before_opening' }) })
  await open()
  type('Amount', '1')
  click('Save')
  expect(await screen.findByText('The date is before the opening date')).toBeTruthy()
  expect(describedBy('Date')).toEqual(['The date is before the opening date'])
})

it('a wrong part is told with the friends, not at the top', async () => {
  serve({ ...handlers(), [ENTRY]: () => failure(422, 'validation', { others: 'exceeds_total' }) })
  await open('/entries/new?type=shared_expense')
  type('Total', '100')
  type('Friend 1', 'p1')
  type('Part of friend 1', '200')
  click('Save')
  await screen.findByText('More than the total')
  expect(screen.getByRole('alert').textContent).toBe('Please check the highlighted fields')
  expect(friendsError()).toBe('More than the total')
})

const lunch = entry({ type: 'expense', from: 'a1', category: 'food', amount: krw(9500) }, { id: 'lunch', description: 'Lunch' })
const dinner = entry({ type: 'shared_expense', from: 'a1', category: 'food', amount: krw(60000), others: [{ counterparty_id: 'p1', amount: krw(20000) }] }, { id: 'dinner', description: 'Dinner' })
const gift = entry({ type: 'pay_for', from: 'a1', counterparty_id: 'p2', amount: krw(30000) }, { id: 'gift' })
const pay = entry({ type: 'income', to: 'a1', source: 'salary', amount: krw(1) }, { id: 'pay', description: 'Pay' })

/** The recent entries, and `refunds` for the purchase that is asked for. */
const withRefunds = (recent: Entry[], refunds: Entry[] = []) => ({
  ...handlers(),
  [RECENT]: (_: unknown, req: Request) => json(200, { items: new URL(req.url).searchParams.has('refund_of') ? refunds : recent }),
})

it('refund above the price warns and still saves', async () => {
  const before = entry({ type: 'refund', to: 'a1', amount: krw(9000), refund_of: 'lunch', category: null, others: [] }, { id: 'r1' })
  serve(withRefunds([lunch, pay], [before]))
  await open()
  type('Other kinds', 'refund')
  expect(options('Purchase')).toEqual(['None', 'Dec 20, 2026 · Lunch · ₩9,500'])
  pick('Category', 'Food')
  type('Purchase', 'lunch')
  // Its category is the purchase's.
  expect(screen.queryByLabelText('Category')).toBeNull()
  type('Amount', '500')
  await waitFor(() => expect(calls().filter((c) => c === RECENT).length).toBeGreaterThan(1))
  await new Promise((r) => setTimeout(r, 20))
  expect(screen.queryByText(/more than the price/)).toBeNull()
  type('Amount', '501')
  expect(await screen.findByText(/more than the price of the purchase, ₩9,500/)).toBeTruthy()
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ type: 'refund', to: 'a1', amount: krw(501), refund_of: 'lunch', category: null, others: [] }])
})

it('a refund of a shared bill asks for the friends’ part', async () => {
  serve(withRefunds([dinner]))
  await open()
  type('Other kinds', 'refund')
  expect(screen.queryByLabelText('Friend 1')).toBeNull()
  type('Purchase', 'dinner')
  expect(field('Friend 1').value).toBe('p1')
  expect(field('Part of friend 1').value).toBe('')
  type('Amount', '6000')
  click('Save')
  // The app does not guess it.
  expect(friendsError()).toBe('Required')
  type('Part of friend 1', '2000')
  expect(screen.getByText('Your part: ₩4,000')).toBeTruthy()
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ refund_of: 'dinner', others: [{ counterparty_id: 'p1', amount: krw(2000) }] }])
})

it('a refund of what was paid for a friend asks for a category only for my part', async () => {
  serve(withRefunds([gift]))
  await open('/entries/new?type=refund&refund_of=gift')
  expect(field('Friend 1').value).toBe('p2')
  type('Amount', '30000')
  type('Part of friend 1', '30000')
  expect(screen.queryByLabelText('Category')).toBeNull()
  type('Part of friend 1', '20000')
  // Required here, so nothing says that it may stay empty.
  expect(describedBy('Category')).toEqual([undefined])
  pick('Category', 'Food')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ refund_of: 'gift', category: 'food', others: [{ counterparty_id: 'p2', amount: krw(20000) }] }])
})

it('the address prefills the form, also with a purchase that is not recent', async () => {
  serve({ ...withRefunds([]), 'GET /api/v1/entries/lunch': () => json(200, lunch) })
  await open('/entries/new?type=refund&refund_of=lunch&account_id=card')
  expect(screen.getByRole('heading', { name: 'New entry' })).toBeTruthy()
  expect(field('Purchase').value).toBe('lunch')
  expect(field('To').value).toBe('card')
})

it('an address with unknown values gives an empty form', async () => {
  serve(handlers())
  await open('/entries/new?type=nothing&account_id=old&refund_of=x&counterparty_id=y')
  expect(screen.getByRole('button', { name: 'Expense' }).getAttribute('aria-pressed')).toBe('true')
  expect(field('Paid from').value).toBe('a1')
})

it('the person page leads to collect, repay and debt forgiven', async () => {
  serve(handlers())
  renderAt('/people/p1')
  const links = await Promise.all(['Collect a debt', 'Repay a debt', 'Debt forgiven'].map((name) => screen.findByRole('link', { name })))
  expect(links.map((l) => l.getAttribute('href'))).toEqual(['collect', 'repay', 'forgiven'].map((t) => `/entries/new?type=${t}&counterparty_id=p1`))
  fireEvent.click(links[2])
  await screen.findByRole('button', { name: 'Save' })
  expect(field('Person').value).toBe('p1')
  type('Amount', '3000')
  click('Save')
  // A choice, so it is never left to confirm.
  expect(describedBy('Category')).toEqual(['Required'])
  pick('Category', 'Food')
  click('Save')
  await screen.findByText('Saved: Debt forgiven · ₩3,000')
  expect(bodies(ENTRY)).toMatchObject([{ type: 'expense', from: null, paid_by: null, forgiven: 'p1', category: 'food', amount: krw(3000) }])
})

it('the form does not open on lists that did not load', async () => {
  serve({ ...handlers(), 'GET /api/v1/categories': () => failure(500, 'internal') })
  renderAt('/')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
})

it('a failed save keeps the form also when the purchase of the address does not exist', async () => {
  // Slow enough to be seen loading.
  const gone = () => new Promise<Response>((r) => setTimeout(() => r(failure(404, 'not_found')), 30))
  serve({ ...handlers(), [ENTRY]: () => failure(500, 'internal'), 'GET /api/v1/entries/gone': gone })
  await open('/entries/new?refund_of=gone')
  const loads = () => calls().filter((c) => c === 'GET /api/v1/entries/gone').length
  const before = loads()
  type('Amount', '9500')
  click('Save')
  await screen.findByRole('alert')
  await waitFor(() => expect(loads()).toBeGreaterThan(before))
  await waitFor(() => expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(false))
  expect(field('Amount').value).toBe('9500')
})

it('a part typed while a friend is being added stays', async () => {
  let release: (() => void) | undefined
  serve({ ...handlers(), [PERSON]: () => new Promise((r) => (release = () => r(json(201, person({ id: 'p1' }))))) })
  await open('/entries/new?type=shared_expense')
  type('Friend 1', 'new')
  type('Name', 'Lan')
  click('Add person')
  await waitFor(() => expect(release).toBeDefined())
  type('Part of friend 1', '2000')
  release!()
  await waitFor(() => expect(field('Friend 1').value).toBe('p1'))
  expect(field('Part of friend 1').value).toBe('2000')
})

it('an error goes with the input it was about', async () => {
  serve(handlers())
  await open()
  type('Paid from', 'friend')
  type('Amount', '1')
  click('Save')
  expect(describedBy('Who paid')).toEqual(['Required'])
  type('Paid from', 'a1')
  expect(screen.queryByRole('alert')).toBeNull()
})

it('a refund never takes the whole for mine when the friend of the bill cannot be chosen', async () => {
  const bill = entry({ type: 'shared_expense', from: 'a1', category: 'food', amount: krw(100), others: [{ counterparty_id: 'p3', amount: krw(50) }] }, { id: 'bill' })
  serve(withRefunds([bill]))
  await open('/entries/new?type=refund&refund_of=bill')
  type('Amount', '100')
  click('Save')
  expect(friendsError()).toBe('Required')
  expect(calls()).not.toContain(ENTRY)
})

it('parts typed for a bill are not sent with a refund that does not show them', async () => {
  serve(withRefunds([lunch]))
  await open('/entries/new?type=refund&refund_of=lunch')
  type('Other kinds', 'shared_expense')
  type('Friend 1', 'p1')
  type('Part of friend 1', '5000')
  type('Other kinds', 'refund')
  expect(field('Purchase').value).toBe('lunch')
  expect(screen.queryByLabelText('Friend 1')).toBeNull()
  type('Amount', '9500')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ refund_of: 'lunch', others: [] }])
})

/** What coming back to the window does: stale queries load again. */
function refocus() {
  focusManager.setFocused(false)
  focusManager.setFocused(true)
}

it('a purchase that loads late still asks for the friends’ part', async () => {
  let down = true
  serve({ ...withRefunds([]), 'GET /api/v1/entries/dinner': () => (down ? offline() : json(200, dinner)) })
  await open('/entries/new?type=refund&refund_of=dinner')
  expect(screen.getByRole('alert').textContent).toBe("Couldn't load the purchase of this refund")
  down = false
  refocus()
  await waitFor(() => expect(screen.queryByRole('alert')).toBeNull())
  expect(field('Purchase').value).toBe('dinner')
  expect(field('Friend 1').value).toBe('p1')
  type('Amount', '6000')
  click('Save')
  expect(friendsError()).toBe('Required')
  expect(calls()).not.toContain(ENTRY)
})

it('a removed row takes its unfinished new friend with it', async () => {
  let release: (() => void) | undefined
  serve({ ...handlers(), [PERSON]: () => new Promise((r) => (release = () => r(json(201, person({ id: 'p1' }))))) })
  await open('/entries/new?type=shared_expense')
  type('Friend 1', 'new')
  type('Name', 'Lan')
  click('Add another friend')
  type('Friend 2', 'p2')
  type('Part of friend 2', '10000')
  click('Add person')
  await waitFor(() => expect(release).toBeDefined())
  click('Remove friend 1')
  expect(field('Friend 1').value).toBe('p2')
  expect(screen.queryByLabelText('Name')).toBeNull()
  release!()
  await new Promise((r) => setTimeout(r, 30))
  expect(field('Friend 1').value).toBe('p2')
  expect(field('Part of friend 1').value).toBe('10000')
})

it('a friend who is archived can have no part in a refund', async () => {
  const bill = entry({ type: 'shared_expense', from: 'a1', category: 'food', amount: krw(100), others: [{ counterparty_id: 'p3', amount: krw(50) }] }, { id: 'bill' })
  serve(withRefunds([bill]))
  await open('/entries/new?type=refund&refund_of=bill')
  type('Amount', '50')
  type('Part of friend 1', '0')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ refund_of: 'bill', others: [] }])
})

it('the chosen purchase stays when newer entries push it off the list', async () => {
  let recent = [pay, lunch]
  serve({
    ...handlers(),
    [RECENT]: (_: unknown, req: Request) => json(200, { items: new URL(req.url).searchParams.has('refund_of') ? [] : recent }),
    'GET /api/v1/entries/lunch': () => json(200, lunch),
  })
  await open('/entries/new?type=refund')
  type('Purchase', 'lunch')
  await waitFor(() => expect(calls()).toContain('GET /api/v1/entries/lunch'))
  recent = [dinner, pay]
  refocus()
  await waitFor(() => expect(options('Purchase').join()).toContain('Dinner'))
  expect(field('Purchase').value).toBe('lunch')
  type('Amount', '100')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ refund_of: 'lunch', category: null }])
})

const cnyAccount = account({ id: 'cny', name: 'Yuan', currency: 'CNY', balance: { amount_minor: 200000, currency: 'CNY' } })
const exchangeAccounts = [account(), cnyAccount]

it('exchange suggests the amount', async () => {
  const queries: string[] = []
  serve({
    ...handlers(),
    'GET /api/v1/accounts': () => json(200, exchangeAccounts),
    'GET /api/v1/rates/convert': (_, req) => {
      queries.push(new URL(req.url).search)
      return json(200, {
        amount: krw(190000),
        rate: { from: 'CNY', to: 'KRW', rate: '190', date: '2026-12-23', source: 'exchange_rate_api' },
      })
    },
  })
  await open()
  type('Other kinds', 'exchange')
  type('From', 'cny')
  type('To', 'a1')
  type('Amount paid', '1000')

  expect(await screen.findByText('About ₩190,000')).toBeTruthy()
  expect(screen.getByText('1 CNY = 190 KRW · Dec 23, 2026 · Exchange Rate API')).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Rates By Exchange Rate API' }).getAttribute('href')).toBe('https://www.exchangerate-api.com')
  expect(queries).toContain('?amount_minor=100000&from=CNY&to=KRW&on=2026-12-23')
  // Never fills by itself.
  expect(field('Amount received').value).toBe('')

  click('Use this amount')
  expect(field('Amount received').value).toBe('190000')
  expect(calls()).not.toContain(ENTRY)

  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([
    {
      type: 'exchange',
      from: 'cny',
      from_amount: { amount_minor: 100000, currency: 'CNY' },
      to: 'a1',
      to_amount: krw(190000),
    },
  ])
})

it('no suggestion without a rate', async () => {
  serve({
    ...handlers(),
    'GET /api/v1/accounts': () => json(200, exchangeAccounts),
    'GET /api/v1/rates/convert': () => json(200, { amount: null, rate: null }),
  })
  await open()
  type('Other kinds', 'exchange')
  type('From', 'cny')
  type('To', 'a1')
  type('Amount paid', '1000')

  await waitFor(() => expect(calls()).toContain('GET /api/v1/rates/convert'))
  expect(screen.queryByRole('button', { name: 'Use this amount' })).toBeNull()
  expect(screen.queryByText(/^About /)).toBeNull()

  type('Amount received', '185000')
  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ type: 'exchange', to_amount: krw(185000) }])
})

it('a typed amount stays', async () => {
  serve({
    ...handlers(),
    'GET /api/v1/accounts': () => json(200, exchangeAccounts),
    'GET /api/v1/rates/convert': () =>
      json(200, {
        amount: krw(190000),
        rate: { from: 'CNY', to: 'KRW', rate: '190', date: '2026-12-23', source: 'user' },
      }),
  })
  await open()
  type('Other kinds', 'exchange')
  type('From', 'cny')
  type('To', 'a1')
  type('Amount received', '188000')
  type('Amount paid', '1000')

  expect(await screen.findByText('About ₩190,000')).toBeTruthy()
  expect(screen.getByText('1 CNY = 190 KRW · Dec 23, 2026 · your rate')).toBeTruthy()
  expect(screen.queryByRole('link', { name: 'Rates By Exchange Rate API' })).toBeNull()
  expect(field('Amount received').value).toBe('188000')

  click('Save')
  await screen.findByText(/^Saved/)
  expect(bodies(ENTRY)).toMatchObject([{ type: 'exchange', to_amount: krw(188000) }])
})

it('the main amount stands first, whatever a kind calls it', async () => {
  serve(handlers())
  await open()
  const first = () => document.querySelector('main form input')
  expect(first()).toBe(field('Amount'))
  type('Other kinds', 'repay')
  expect(first()).toBe(field('Principal'))
  type('Other kinds', 'exchange')
  expect(first()).toBe(field('Amount paid'))
  click('Save')
  expect(describedBy('Amount paid')).toContain('Required')
})

it('shows the five categories used most, and the others on request', async () => {
  const many = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'].map((key) => category(key, { name: key.toUpperCase() }))
  const used = ['h', 'g', 'h'].map((key, i) => entry({ type: 'expense', from: 'a1', category: key, amount: krw(1) }, { id: `u${i}` }))
  serve({ ...handlers(used), 'GET /api/v1/categories': () => json(200, many) })
  await open()
  expect(names('Category')).toEqual(['H', 'G', 'A', 'B', 'C', 'All'])
  pick('Category', 'All')
  expect(names('Category')).toEqual(['H', 'G', 'A', 'B', 'C', 'D', 'E', 'F', 'All'])
  pick('Category', 'F')
  // The chosen one stays in sight.
  pick('Category', 'All')
  expect(names('Category')).toEqual(['H', 'G', 'A', 'B', 'C', 'F', 'All'])
  expect(picked('Category')).toEqual(['F'])
  pick('Category', 'F')
  expect(picked('Category')).toEqual([])
})

it('categories with the same name show their parent', async () => {
  const same = [category('living'), category('x', { name: 'Gifts', parent_key: 'living' }), category('y', { name: 'Gifts' }), category('food', { parent_key: 'living' })]
  serve({ ...handlers(), 'GET /api/v1/categories': () => json(200, same) })
  await open()
  expect(names('Category')).toEqual(['Living costs', 'Living costs › Gifts', 'Gifts', 'Food'])
})
