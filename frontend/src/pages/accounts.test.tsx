import { account, bodies, calls, failure, json, me, renderAt, serve } from '@/test/app'
import { cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { focusManager } from '@tanstack/react-query'
import { afterEach, expect, it, vi } from 'vitest'

const LIST = 'GET /api/v1/accounts'
const CREATE = 'POST /api/v1/accounts'
const PATCH = 'PATCH /api/v1/accounts/a1'
const ENTRY = 'POST /api/v1/entries'

const signedIn = { 'GET /api/v1/me': () => json(200, me) }
const value = (label: string) => (screen.getByLabelText(label) as HTMLInputElement).value
const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })
const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
const describedBy = (label: string) =>
  (screen.getByLabelText(label).getAttribute('aria-describedby') ?? '').split(' ').map((id) => document.getElementById(id)?.textContent)

const STALE = "Couldn't load the latest numbers. These may be out of date."
const offline = () => Promise.reject(new TypeError('offline'))

/** Late on the 21st in Los Angeles, but already the 22nd in UTC and in Seoul. */
function inLosAngeles() {
  vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-22T02:00:00Z') })
  return { 'GET /api/v1/me': () => json(200, { ...me, timezone: 'America/Los_Angeles' }) }
}

/** What coming back to the window does: stale queries load again. */
function refocus() {
  focusManager.setFocused(false)
  focusManager.setFocused(true)
}

afterEach(() => {
  vi.useRealTimers()
  window.dispatchEvent(new Event('online'))
})

async function openAccount() {
  renderAt('/accounts/a1')
  await screen.findByRole('heading', { name: 'Shinhan' })
}

function compare(real: string, reason = 'Forgot something') {
  type('Real balance', real)
  type('Reason', reason)
  click('Compare and adjust')
}

it('first account from home', async () => {
  const saved: unknown[] = []
  serve({
    ...inLosAngeles(),
    [LIST]: () => json(200, saved),
    [CREATE]: () => {
      saved.push(account({ name: 'Kakao Bank' }))
      return json(201, saved[0])
    },
  })
  renderAt('/')
  await screen.findByText("Welcome! Let's add your first account.")
  type('Name', 'Kakao Bank')
  type('Opening balance', '9.500')
  expect(describedBy('Opening balance')[0]).toContain('₩9,500')
  click('Save')
  expect(await screen.findByRole('heading', { name: 'Accounts' })).toBeTruthy()
  expect(await screen.findByRole('link', { name: /Kakao Bank/ })).toBeTruthy()
  expect(bodies(CREATE)).toEqual([
    { name: 'Kakao Bank', kind: 'bank', currency: 'KRW', is_cash: true, opened_on: '2026-12-21', opening_balance: krw(9500) },
  ])
})

it('home shows no welcome while the accounts load, nor when there are some', async () => {
  let release: ((r: Response) => void) | undefined
  serve({ ...signedIn, [LIST]: () => new Promise<Response>((r) => (release = r)) })
  renderAt('/')
  await screen.findByText('Hello, Minh')
  await waitFor(() => expect(release).toBeDefined())
  expect(screen.queryByText(/^Welcome!/)).toBeNull()
  release!(json(200, [account()]))
  await new Promise((r) => setTimeout(r, 20))
  expect(screen.queryByText(/^Welcome!/)).toBeNull()
})

it('lists open accounts in groups and keeps archived ones closed', async () => {
  serve({
    ...signedIn,
    [LIST]: () =>
      json(200, [
        account(),
        account({ id: 'a2', name: 'Savings', is_cash: false }),
        account({ id: 'a3', name: 'Visa', kind: 'credit_card', is_cash: false, balance: krw(40000) }),
        account({ id: 'a4', name: 'Old bank', archived: true, balance: krw(0) }),
      ]),
  })
  renderAt('/accounts')
  await screen.findByRole('heading', { name: 'My cash' })
  const group = (name: string) =>
    within(screen.getByRole('heading', { name }).closest('section')!).getAllByRole('link').map((l) => l.textContent)
  expect(group('My cash')).toEqual(['ShinhanBank account₩100,000'])
  expect(group('Other assets')).toEqual(['SavingsBank account₩100,000'])
  expect(group('Debts')).toEqual(['VisaCredit card₩40,000'])
  const details = screen.getByText('Archived').closest('details')!
  expect(details.open).toBe(false)
  expect(details.textContent).toContain('Old bank')
})

it('adds a card in place, without the cash question, and closes the form', async () => {
  const saved = [account()]
  serve({
    ...signedIn,
    [LIST]: () => json(200, saved),
    [CREATE]: () => {
      saved.push(account({ id: 'a2', name: 'Visa', kind: 'credit_card', is_cash: false }))
      return json(201, saved[1])
    },
  })
  renderAt('/accounts')
  await screen.findByRole('link', { name: /Shinhan/ })
  click('Add account')
  expect((screen.getByLabelText('Counts as my cash') as HTMLInputElement).checked).toBe(true)
  type('Name', 'Visa')
  type('Type', 'credit_card')
  expect(screen.queryByLabelText('Counts as my cash')).toBeNull()
  type('Currency', 'USD')
  type('Opening balance', '1,234.5')
  click('Save')
  expect(await screen.findByRole('link', { name: /Visa/ })).toBeTruthy()
  await waitFor(() => expect(screen.queryByLabelText('Name')).toBeNull())
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Add account' }))
  expect(bodies(CREATE)).toMatchObject([
    { kind: 'credit_card', currency: 'USD', is_cash: false, opening_balance: { amount_minor: 123450, currency: 'USD' } },
  ])
})

it('a bank account can stay out of my cash', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, []), [CREATE]: () => json(201, account()) })
  renderAt('/accounts')
  fireEvent.click(await screen.findByRole('button', { name: 'Add account' }))
  type('Name', 'Savings')
  fireEvent.click(screen.getByLabelText('Counts as my cash'))
  click('Save')
  await waitFor(() => expect(bodies(CREATE)).toMatchObject([{ kind: 'bank', is_cash: false }]))
})

it('shows an error when the accounts do not load', async () => {
  serve({ ...signedIn, [LIST]: () => failure(500, 'internal') })
  renderAt('/accounts')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
})

it('shows a field error from the server', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, []), [CREATE]: () => failure(422, 'validation', { opened_on: 'in_future' }) })
  renderAt('/')
  await screen.findByText(/^Welcome!/)
  type('Name', 'Kakao Bank')
  click('Save')
  expect((await screen.findByRole('alert')).textContent).toBe('Please check the highlighted fields')
  expect(describedBy('Opening date')).toContain("The date can't be in the future")
})

it('sends nothing when an amount does not parse', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [account()]) })
  await openAccount()
  compare('12.5')
  expect(describedBy('Real balance')).toContain('Invalid')
  type('Opening balance', '9,50')
  click('Change opening balance')
  expect(describedBy('Opening balance')).toContain('Invalid')
  cleanup()
  renderAt('/accounts')
  fireEvent.click(await screen.findByRole('button', { name: 'Add account' }))
  type('Name', 'Visa')
  type('Opening balance', '')
  click('Save')
  expect(describedBy('Opening balance')).toContain('Invalid')
  expect(calls().filter((c) => !c.startsWith('GET'))).toEqual([])
})

it('edits the opening balance', async () => {
  let current = account()
  let release: (() => void) | undefined
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [PATCH]: () =>
      new Promise<Response>((r) => {
        release = () => {
          current = account({ opening_balance: krw(50000), balance: krw(120000) })
          r(json(200, current))
        }
      }),
  })
  await openAccount()
  expect((screen.getByLabelText('Opening balance') as HTMLInputElement).value).toBe('30000')
  expect(screen.getByText(/Dec 1, 2026/)).toBeTruthy()
  type('Opening balance', '50,000')
  click('Change opening balance')
  await waitFor(() => expect(release).toBeDefined())
  expect((screen.getByRole('button', { name: 'Change opening balance' }) as HTMLButtonElement).disabled).toBe(true)
  release!()
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(screen.getByText('₩120,000')).toBeTruthy()
  expect(bodies(PATCH)).toEqual([{ opening_balance: krw(50000) }])
})

it('renames with only the name', async () => {
  let current = account()
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [PATCH]: () => {
      current = account({ name: 'Shinhan 2' })
      return json(200, current)
    },
  })
  await openAccount()
  type('Name', 'Shinhan 2')
  click('Rename')
  expect(await screen.findByRole('heading', { name: 'Shinhan 2' })).toBeTruthy()
  expect(bodies(PATCH)).toEqual([{ name: 'Shinhan 2' }])
})

it.each([
  ['a bank account', account(), '95,000', -5000],
  ['a card', account({ kind: 'credit_card', is_cash: false, balance: krw(40000) }), '42,000', 2000],
])('real balance becomes an adjustment: %s', async (_, shown, real, amount) => {
  let current = shown
  let key: string | null = null
  serve({
    ...inLosAngeles(),
    [LIST]: () => json(200, [current]),
    [ENTRY]: (_body, req) => {
      key = req.headers.get('idempotency-key')
      current = { ...shown, balance: krw(shown.balance.amount_minor + amount) }
      return json(201, { id: 'e1' })
    },
  })
  await openAccount()
  compare(real)
  expect(await screen.findByText('Balance adjusted')).toBeTruthy()
  expect(screen.getByText(`₩${real}`)).toBeTruthy()
  expect(bodies(ENTRY)).toEqual([
    { type: 'adjustment', account: 'a1', amount: krw(amount), occurred_on: '2026-12-21', description: 'Forgot something' },
  ])
  expect(key).toMatch(/^[0-9a-f]{32}$/)
})

it('balances that match post nothing', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [account()]) })
  await openAccount()
  compare('100,000')
  expect(await screen.findByText('The balances match. Nothing to adjust.')).toBeTruthy()
  expect(calls()).not.toContain(ENTRY)
})

it('compares with the balance on the server, not an old one on the screen', async () => {
  let current = account()
  serve({ ...signedIn, [LIST]: () => json(200, [current]) })
  await openAccount()
  current = account({ balance: krw(95000) }) // saved on another device
  compare('95,000')
  expect(await screen.findByText('The balances match. Nothing to adjust.')).toBeTruthy()
  expect(calls()).not.toContain(ENTRY)
})

it('adjusts nothing when the current balance cannot be read', async () => {
  let up = true
  serve({ ...signedIn, [LIST]: () => (up ? json(200, [account()]) : failure(500, 'internal')) })
  await openAccount()
  up = false
  compare('95,000')
  expect(await screen.findByText('Something went wrong. Please try again.')).toBeTruthy()
  expect(calls()).not.toContain(ENTRY)
})

it('a retry keeps the idempotency key; a finished save takes a new one', async () => {
  const keys: (string | null)[] = []
  const answers = [
    () => Promise.reject(new TypeError('timeout')),
    () => failure(409, 'idempotency_key_reused'),
    () => json(201, { id: 'e1' }),
    () => json(201, { id: 'e2' }),
  ]
  let balance = 100000
  serve({
    ...signedIn,
    [LIST]: () => json(200, [account({ balance: krw(balance) })]),
    [ENTRY]: (_body, req) => {
      keys.push(req.headers.get('idempotency-key'))
      if (keys.length === 2) balance = 96000 // what the first save made
      return answers[keys.length - 1]()
    },
  })
  const idle = () =>
    waitFor(() => expect((screen.getByRole('button', { name: 'Compare and adjust' }) as HTMLButtonElement).disabled).toBe(false))
  await openAccount()
  compare('95,000')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  await idle()
  click('Compare and adjust')
  await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/^An earlier save already went through/))
  expect(await screen.findByText('₩96,000')).toBeTruthy()
  await idle()
  click('Compare and adjust')
  await screen.findByText('Balance adjusted')
  compare('90,000')
  await waitFor(() => expect(keys).toHaveLength(4))
  await screen.findByText('Balance adjusted')
  expect(keys[1]).toBe(keys[0])
  expect(new Set(keys).size).toBe(3)
})

it('balances that match after a lost answer end that save: the next one takes a new key', async () => {
  const keys: (string | null)[] = []
  let balance = 100000
  serve({
    ...signedIn,
    [LIST]: () => json(200, [account({ balance: krw(balance) })]),
    [ENTRY]: (_body, req) => {
      keys.push(req.headers.get('idempotency-key'))
      balance = 95000
      return keys.length === 1 ? offline() : json(201, { id: 'e2' })
    },
  })
  await openAccount()
  compare('95,000')
  await screen.findByText('₩95,000')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Compare and adjust' }) as HTMLButtonElement).disabled).toBe(false))
  click('Compare and adjust')
  await screen.findByText('The balances match. Nothing to adjust.')
  compare('90,000')
  await screen.findByText('Balance adjusted')
  expect(keys[1]).not.toBe(keys[0])
})

it('a field error without an input is told in the alert', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [account()]), [ENTRY]: () => failure(422, 'validation', { occurred_on: 'before_opening' }) })
  await openAccount()
  compare('95,000')
  expect((await screen.findByRole('alert')).textContent).toBe('The date is before the opening date')
})

it('archive refused', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [account()]), [PATCH]: () => failure(409, 'balance_not_zero') })
  await openAccount()
  click('Archive')
  expect((await screen.findByRole('alert')).textContent).toBe("The balance isn't 0. Move or adjust it first.")
  expect(bodies(PATCH)).toEqual([{ archived: true }])
})

it('an archived account offers rename and unarchive only', async () => {
  let current = account({ archived: true, balance: krw(0) })
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [PATCH]: () => {
      current = account({ balance: krw(0) })
      return json(200, current)
    },
  })
  await openAccount()
  expect(within(screen.getByRole('main')).getAllByRole('button').map((b) => b.textContent)).toEqual(['Rename', 'Unarchive'])
  click('Unarchive')
  expect(await screen.findByRole('button', { name: 'Archive' })).toBeTruthy()
  expect(bodies(PATCH)).toEqual([{ archived: false }])
})

it('an unknown account is a page not found', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [account()]) })
  renderAt('/accounts/nope')
  expect(await screen.findByRole('heading', { name: 'Page not found' })).toBeTruthy()
})

it('next user sees nothing cached', async () => {
  let release: ((r: Response) => void) | undefined
  const lan = { ...me, id: 'u2', display_name: 'Lan' }
  let user: typeof me | undefined = me
  serve({
    'GET /api/v1/me': () => (user ? json(200, user) : failure(401, 'unauthenticated')),
    [LIST]: () => (user === me ? json(200, [account({ name: 'Secret of A' })]) : new Promise<Response>((r) => (release = r))),
    'POST /api/v1/auth/logout': () => {
      user = undefined
      return new Response(null, { status: 204 })
    },
    'POST /api/v1/auth/login': () => json(200, (user = lan)),
  })
  renderAt('/accounts')
  await screen.findByText('Secret of A')
  fireEvent.click(screen.getByRole('link', { name: 'Settings' }))
  fireEvent.click(await screen.findByRole('button', { name: 'Log out' }))
  await screen.findByRole('heading', { name: 'Log in' })
  expect(screen.queryByRole('navigation')).toBeNull()

  let seen = false
  const observer = new MutationObserver(() => {
    seen ||= document.body.textContent!.includes('Secret of A')
  })
  observer.observe(document.body, { childList: true, subtree: true, characterData: true })
  type('Email', 'b@b.co')
  type('Password', 'correct horse battery')
  click('Log in')
  await screen.findByText('Hello, Lan')
  fireEvent.click(screen.getByRole('link', { name: 'Accounts' }))
  await screen.findByRole('heading', { name: 'Accounts' })
  await waitFor(() => expect(release).toBeDefined())
  expect(screen.queryByText('Secret of A')).toBeNull()
  release!(json(200, [account({ id: 'b1', name: 'Bank of B' })]))
  await screen.findByText('Bank of B')
  observer.disconnect()
  expect(seen).toBe(false)
})

it('offline, compare says so and posts nothing, also once online again', async () => {
  let up = true
  serve({ ...signedIn, [LIST]: () => (up ? json(200, [account()]) : offline()), [ENTRY]: () => json(201, { id: 'e1' }) })
  await openAccount()
  up = false
  window.dispatchEvent(new Event('offline'))
  compare('95,000')
  expect(await screen.findByText('Something went wrong. Please try again.')).toBeTruthy()
  const before = calls().length
  up = true
  window.dispatchEvent(new Event('online'))
  await waitFor(() => expect(calls().length).toBeGreaterThan(before)) // the accounts load again
  await waitFor(() => expect(screen.queryByText(STALE)).toBeNull())
  expect(calls()).not.toContain(ENTRY)
})

it('offline, the accounts page shows its alert', async () => {
  serve({ ...signedIn, [LIST]: offline })
  renderAt('/')
  await screen.findByText('Hello, Minh')
  window.dispatchEvent(new Event('offline'))
  fireEvent.click(screen.getByRole('link', { name: 'Accounts' }))
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
})

it('a replayed save is not reported as a new one', async () => {
  const keys: (string | null)[] = []
  let balance = 100000
  serve({
    ...signedIn,
    [LIST]: () => json(200, [account({ balance: krw(balance) })]),
    [ENTRY]: (_body, req) => {
      keys.push(req.headers.get('idempotency-key'))
      if (keys.length === 1) {
        balance = 90000
        return json(200, { id: 'e1' }) // the entry of an earlier save with this key
      }
      return json(201, { id: 'e2' })
    },
  })
  await openAccount()
  compare('95,000')
  expect((await screen.findByRole('alert')).textContent).toMatch(/^An earlier save already went through/)
  expect(await screen.findByText('₩90,000')).toBeTruthy()
  expect(screen.queryByText('Balance adjusted')).toBeNull()
  expect(value('Real balance')).toBe('95,000')
  expect(value('Reason')).toBe('Forgot something')
  await waitFor(() => expect((screen.getByRole('button', { name: 'Compare and adjust' }) as HTMLButtonElement).disabled).toBe(false))
  click('Compare and adjust')
  await screen.findByText('Balance adjusted')
  expect(keys[1]).not.toBe(keys[0])
})

it.each(['/accounts', '/accounts/a1'])('old numbers stay, with a warning, when %s cannot reload', async (path) => {
  let up = true
  serve({ ...signedIn, [LIST]: () => (up ? json(200, [account()]) : failure(500, 'internal')) })
  renderAt(path)
  await screen.findByText('₩100,000')
  expect(screen.queryByRole('alert')).toBeNull()
  up = false
  refocus()
  expect((await screen.findByRole('alert')).textContent).toBe(STALE)
  expect(screen.getByText('₩100,000')).toBeTruthy()
})

it('an account whose save lost its answer still shows up', async () => {
  const saved = [account()]
  serve({
    ...signedIn,
    [LIST]: () => json(200, saved),
    [CREATE]: () => {
      saved.push(account({ id: 'a2', name: 'Visa' }))
      return offline()
    },
  })
  renderAt('/accounts')
  await screen.findByRole('link', { name: /Shinhan/ })
  click('Add account')
  type('Name', 'Visa')
  click('Save')
  expect(await screen.findByRole('link', { name: /Visa/ })).toBeTruthy()
  expect(screen.getByRole('alert').textContent).toBe('Something went wrong. Please try again.')
})

it('the name and the opening balance follow the server until they are edited', async () => {
  let current = account()
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [PATCH]: (body) => {
      current = { ...current, ...(body as object) }
      return json(200, current)
    },
  })
  await openAccount()
  current = account({ name: 'Woori', opening_balance: krw(40000) }) // saved on another device
  refocus()
  await screen.findByRole('heading', { name: 'Woori' })
  expect(value('Name')).toBe('Woori')
  expect(value('Opening balance')).toBe('40000')

  type('Name', 'Mine')
  type('Opening balance', '50,000')
  current = account({ name: 'Hana', opening_balance: krw(45000) })
  refocus()
  await screen.findByRole('heading', { name: 'Hana' })
  expect(value('Name')).toBe('Mine')
  expect(value('Opening balance')).toBe('50,000')

  const input = screen.getByLabelText('Opening balance')
  input.focus()
  click('Change opening balance')
  await screen.findByText('Saved')
  expect(value('Opening balance')).toBe('50000')
  expect(document.activeElement).toBe(input)
  click('Rename')
  await screen.findByRole('heading', { name: 'Mine' })
  await waitFor(() => expect(screen.getAllByText('Saved')).toHaveLength(2))
  current = account({ name: 'Kookmin', opening_balance: krw(60000) })
  refocus()
  await screen.findByRole('heading', { name: 'Kookmin' })
  expect(value('Name')).toBe('Kookmin')
  expect(value('Opening balance')).toBe('60000')
})

it('the sign button changes the sign and keeps the keypad open', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [account()]), [PATCH]: () => json(200, account()) })
  await openAccount()
  for (const [label, typed] of [['Opening balance', '5,000'], ['Real balance', '7,000']]) {
    type(label, typed)
    click(`Change sign: ${label}`)
    expect(value(label)).toBe(`-${typed}`)
    expect(document.activeElement).toBe(screen.getByLabelText(label))
    click(`Change sign: ${label}`)
    expect(value(label)).toBe(typed)
  }
  type('Opening balance', '－5,000') // full-width, typed by hand
  click('Change sign: Opening balance')
  expect(value('Opening balance')).toBe('5,000')
  expect(calls().filter((c) => !c.startsWith('GET'))).toEqual([])
  click('Change sign: Opening balance')
  click('Change opening balance')
  await waitFor(() => expect(bodies(PATCH)).toEqual([{ opening_balance: krw(-5000) }]))
})

it('a new account can start below zero', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, []), [CREATE]: () => json(201, account()) })
  renderAt('/')
  await screen.findByText(/^Welcome!/)
  type('Name', 'Overdrawn')
  type('Opening balance', '5,000')
  click('Change sign: Opening balance')
  click('Save')
  await waitFor(() => expect(bodies(CREATE)).toMatchObject([{ opening_balance: krw(-5000) }]))
})

it('a saved account stays right when the reload after it fails', async () => {
  let current = account()
  let up = true
  serve({
    ...signedIn,
    [LIST]: () => (up ? json(200, [current, account({ id: 'a2', name: 'Visa' })]) : failure(500, 'internal')),
    [PATCH]: (body) => {
      up = false
      const { opening_balance, name } = body as { opening_balance?: ReturnType<typeof krw>; name?: string }
      if (opening_balance) current = { ...current, opening_balance, balance: krw(opening_balance.amount_minor + 70000) }
      if (name) current = { ...current, name }
      return json(200, current)
    },
  })
  await openAccount()
  type('Opening balance', '50,000')
  click('Change opening balance')
  await screen.findByText('Saved')
  await screen.findByText(STALE)
  expect(value('Opening balance')).toBe('50000')
  expect(screen.getByText('₩120,000')).toBeTruthy()
  click('Change opening balance')
  await waitFor(() => expect(bodies(PATCH)).toEqual([{ opening_balance: krw(50000) }, { opening_balance: krw(50000) }]))

  type('Name', 'Woori')
  click('Rename')
  expect(await screen.findByRole('heading', { name: 'Woori' })).toBeTruthy()
  await waitFor(() => expect(screen.getAllByText('Saved')).toHaveLength(2))
  expect(value('Name')).toBe('Woori')
  fireEvent.click(screen.getByRole('link', { name: 'Accounts' }))
  expect(await screen.findByRole('link', { name: /Woori/ })).toBeTruthy()
  expect(screen.getByRole('link', { name: /Visa/ })).toBeTruthy()
})

it.each([
  ['Opening balance', 'Change opening balance', '50,000', '60,000'],
  ['Name', 'Rename', 'Woori', 'Hana'],
])('text typed while a save runs is kept: %s', async (label, button, sent, later) => {
  let release: (() => void) | undefined
  serve({
    ...signedIn,
    [LIST]: () => json(200, [account()]),
    [PATCH]: () => new Promise<Response>((r) => (release = () => r(json(200, account())))),
  })
  await openAccount()
  type(label, sent)
  click(button)
  await waitFor(() => expect(release).toBeDefined())
  type(label, later)
  release!()
  await screen.findByText('Saved')
  expect(value(label)).toBe(later)
})

it('an archive that arrived shows no error when its answer is lost', async () => {
  let current = account({ balance: krw(0) })
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [PATCH]: () => {
      current = { ...current, archived: true }
      return offline()
    },
  })
  await openAccount()
  click('Archive')
  const button = (await screen.findByRole('button', { name: 'Unarchive' })) as HTMLButtonElement
  await waitFor(() => expect(button.disabled).toBe(false))
  expect(screen.queryByRole('alert')).toBeNull()
})
