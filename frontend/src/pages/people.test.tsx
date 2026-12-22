import { bodies, calls, click, describedBy, failure, json, me, person, renderAt, serve, type } from '@/test/app'
import { act, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'

const LIST = 'GET /api/v1/counterparties'
const CREATE = 'POST /api/v1/counterparties'
const PATCH = 'PATCH /api/v1/counterparties/p1'
const ENTRY = 'POST /api/v1/entries'

const signedIn = { 'GET /api/v1/me': () => json(200, me) }
const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })
const button = (name: string) => screen.getByRole('button', { name }) as HTMLButtonElement
const value = (label: string) => (screen.getByLabelText(label) as HTMLInputElement).value
const offline = () => Promise.reject(new TypeError('offline'))

afterEach(() => void vi.useRealTimers())

async function openPerson() {
  renderAt('/people/p1')
  await screen.findByRole('heading', { name: 'Lan' })
}

it('shows net balances by sign', async () => {
  serve({
    ...signedIn,
    [LIST]: () =>
      json(200, [
        person({ balances: [krw(30000), { amount_minor: -500, currency: 'USD' }] }),
        person({ id: 'p2', name: 'Minh' }),
        person({ id: 'p3', name: 'Old friend', archived: true }),
      ]),
  })
  renderAt('/')
  const nav = await screen.findByRole('navigation')
  within(nav).getByRole('link', { name: 'People' }).click()
  const lan = await screen.findByRole('link', { name: /Lan/ })
  expect(within(lan).getByText('Owes you ₩30,000')).toBeTruthy()
  expect(within(lan).getByText('You owe $5.00')).toBeTruthy()
  expect(within(screen.getByRole('link', { name: /Minh/ })).getByText('Nothing owed')).toBeTruthy()
  const details = screen.getByText('Archived').closest('details')!
  expect(details.open).toBe(false)
  expect(within(details).getByText('Old friend')).toBeTruthy()
  expect(within(details).queryByText('Lan')).toBeNull()

  lan.click()
  await screen.findByRole('heading', { name: 'Lan' })
  expect(screen.getByText('Owes you ₩30,000')).toBeTruthy()
  expect(screen.getByText('You owe $5.00')).toBeTruthy()
})

it('adds a person once', async () => {
  const saved = [person()]
  let release: (() => void) | undefined
  serve({
    ...signedIn,
    [LIST]: () => json(200, saved),
    [CREATE]: () =>
      new Promise<Response>((r) => {
        release = () => {
          saved.push(person({ id: 'p2', name: 'Minh' }))
          r(json(201, saved[1]))
        }
      }),
  })
  renderAt('/people')
  await screen.findByRole('link', { name: /Lan/ })
  click('Add person')
  type('Name', 'Minh')
  click('Save')
  click('Save')
  await waitFor(() => expect(release).toBeDefined())
  expect(button('Save').disabled).toBe(true)
  release!()
  expect(await screen.findByRole('link', { name: /Minh/ })).toBeTruthy()
  await waitFor(() => expect(screen.queryByLabelText('Name')).toBeNull())
  expect(document.activeElement).toBe(button('Add person'))
  expect(bodies(CREATE)).toEqual([{ name: 'Minh' }])
})

it('a person whose save lost its answer still shows up', async () => {
  const saved = [person()]
  serve({
    ...signedIn,
    [LIST]: () => json(200, saved),
    [CREATE]: () => {
      saved.push(person({ id: 'p2', name: 'Minh' }))
      return offline()
    },
  })
  renderAt('/people')
  await screen.findByRole('link', { name: /Lan/ })
  click('Add person')
  type('Name', 'Minh')
  click('Save')
  expect(await screen.findByRole('link', { name: /Minh/ })).toBeTruthy()
  expect(screen.getByRole('alert').textContent).toBe('Something went wrong. Please try again.')
})

it('a save that ends late leaves an add form that was reopened', async () => {
  const saved = [person()]
  let release: (() => void) | undefined
  serve({
    ...signedIn,
    [LIST]: () => json(200, saved),
    [CREATE]: () =>
      new Promise<Response>((r) => {
        release = () => {
          saved.push(person({ id: 'p2', name: 'Minh' }))
          r(json(201, saved[1]))
        }
      }),
  })
  renderAt('/people')
  await screen.findByRole('link', { name: /Lan/ })
  click('Add person')
  type('Name', 'Minh')
  click('Save')
  await waitFor(() => expect(release).toBeDefined())
  click('Add person')
  click('Add person')
  type('Name', 'Hoa')
  screen.getByLabelText('Name').focus()
  release!()
  await screen.findByRole('link', { name: /Minh/ })
  await act(() => new Promise((r) => setTimeout(r, 20)))
  expect(value('Name')).toBe('Hoa')
  expect(document.activeElement).toBe(screen.getByLabelText('Name'))
})

it("a person's name has its own word in Chinese", async () => {
  serve({ 'GET /api/v1/me': () => json(200, { ...me, locale: 'zh' }), [LIST]: () => json(200, [person()]) })
  await openPerson()
  expect(value('姓名')).toBe('Lan')
  screen.getByRole('link', { name: '联系人' }).click()
  await screen.findByRole('heading', { name: '联系人' })
  click('添加联系人')
  expect(value('姓名')).toBe('')
})

it('opening debt posts a direction', async () => {
  // Already the 22nd in Seoul, still the 21st in the profile's zone.
  vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-22T02:00:00Z') })
  let current = person()
  const keys: (string | null)[] = []
  serve({
    'GET /api/v1/me': () => json(200, { ...me, timezone: 'America/Los_Angeles' }),
    [LIST]: () => json(200, [current]),
    [ENTRY]: (_body, req) => {
      keys.push(req.headers.get('idempotency-key'))
      current = person({ balances: keys.length === 1 ? [krw(30000)] : [krw(30000), { amount_minor: -500, currency: 'USD' }] })
      return json(201, { id: `e${keys.length}` })
    },
  })
  await openPerson()
  expect(value('Currency')).toBe('KRW')
  expect(describedBy('Date')).toEqual(['What was owed at the start of that day, from before you began recording'])
  type('Amount', '30,000')
  click('Add opening balance')
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(screen.getByText('Owes you ₩30,000')).toBeTruthy()
  expect(value('Amount')).toBe('')

  type('Direction', 'owed_by_me')
  type('Currency', 'USD')
  type('Amount', '5')
  type('Date', '2026-12-01')
  click('Add opening balance')
  expect(await screen.findByText('You owe $5.00')).toBeTruthy()
  const debt = { type: 'opening_balance', counterparty_id: 'p1' }
  expect(bodies(ENTRY)).toEqual([
    { ...debt, direction: 'owed_to_me', amount: krw(30000), occurred_on: '2026-12-21' },
    { ...debt, direction: 'owed_by_me', amount: { amount_minor: 500, currency: 'USD' }, occurred_on: '2026-12-01' },
  ])
  expect(keys[0]).toMatch(/^[0-9a-f]{32}$/)
  expect(keys[1]).not.toBe(keys[0])
})

it('an opening debt that arrived is a success on the retry', async () => {
  let current = person()
  const keys: (string | null)[] = []
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [ENTRY]: (_body, req) => {
      keys.push(req.headers.get('idempotency-key'))
      current = person({ balances: [krw(30000)] })
      return keys.length === 1 ? failure(502, 'bad_gateway') : json(200, { id: 'e1' })
    },
  })
  await openPerson()
  type('Amount', '30,000')
  click('Add opening balance')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  await waitFor(() => expect(button('Add opening balance').disabled).toBe(false))
  expect(value('Amount')).toBe('30,000')
  click('Add opening balance')
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(screen.queryByRole('alert')).toBeNull()
  expect(keys[1]).toBe(keys[0])
})

it('an opening debt that arrived and was then changed is told, and the next save is a new one', async () => {
  let current = person()
  const keys: (string | null)[] = []
  const answers = [offline, () => failure(409, 'idempotency_key_reused'), () => json(201, { id: 'e2' })]
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [ENTRY]: (_body, req) => {
      keys.push(req.headers.get('idempotency-key'))
      current = person({ balances: [krw(30000)] })
      return answers[keys.length - 1]()
    },
  })
  const idle = () => waitFor(() => expect(button('Add opening balance').disabled).toBe(false))
  await openPerson()
  type('Amount', '30,000')
  click('Add opening balance')
  await screen.findByRole('alert')
  await idle()
  type('Amount', '40,000')
  click('Add opening balance')
  await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/^An earlier save already went through/))
  await idle()
  expect(value('Amount')).toBe('40,000')
  click('Add opening balance')
  await screen.findByText('Saved')
  expect(keys[1]).toBe(keys[0])
  expect(keys[2]).not.toBe(keys[0])
})

it('an amount typed while the opening debt is saved is kept', async () => {
  let release: (() => void) | undefined
  serve({
    ...signedIn,
    [LIST]: () => json(200, [person()]),
    [ENTRY]: () => new Promise<Response>((r) => (release = () => r(json(201, { id: 'e1' })))),
  })
  await openPerson()
  type('Amount', '30,000')
  click('Add opening balance')
  await waitFor(() => expect(release).toBeDefined())
  type('Amount', '40,000')
  release!()
  await screen.findByText('Saved')
  expect(value('Amount')).toBe('40,000')
})

it('opening exists is told in the alert', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [person()]), [ENTRY]: () => failure(422, 'validation', { counterparty_id: 'opening_exists' }) })
  await openPerson()
  type('Amount', '30,000')
  click('Add opening balance')
  expect((await screen.findByRole('alert')).textContent).toBe(
    'There is already an opening balance with this person in this currency and direction',
  )
})

it('an opening debt needs an amount above 0', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [person()]), [ENTRY]: () => failure(422, 'validation', { amount: 'not_positive' }) })
  await openPerson()
  click('Add opening balance')
  expect(describedBy('Amount')).toContain('Invalid')
  expect(calls()).not.toContain(ENTRY)
  type('Amount', '0')
  click('Add opening balance')
  await waitFor(() => expect(describedBy('Amount')).toContain('Must be more than 0'))
})

it('renames a person, also when the reload after it fails', async () => {
  let up = true
  serve({
    ...signedIn,
    [LIST]: () => (up ? json(200, [person()]) : failure(500, 'internal')),
    [PATCH]: () => {
      up = false
      return json(200, person({ name: 'Lan Anh' }))
    },
  })
  await openPerson()
  type('Name', 'Lan Anh')
  click('Rename')
  expect(await screen.findByRole('heading', { name: 'Lan Anh' })).toBeTruthy()
  expect(await screen.findByText("Couldn't load the latest numbers. These may be out of date.")).toBeTruthy()
  expect(bodies(PATCH)).toEqual([{ name: 'Lan Anh' }])
})

it('a rename that arrived shows no error when its answer is lost', async () => {
  let current = person()
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [PATCH]: () => {
      current = person({ name: 'Lan Anh' })
      return offline()
    },
  })
  await openPerson()
  type('Name', 'Lan Anh ') // the server trims it
  click('Rename')
  expect(await screen.findByRole('heading', { name: 'Lan Anh' })).toBeTruthy()
  await waitFor(() => expect(button('Archive').disabled).toBe(false))
  expect(screen.queryByRole('alert')).toBeNull()
})

it('a name in use is told', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [person()]), [PATCH]: () => failure(409, 'name_in_use') })
  await openPerson()
  type('Name', 'Minh')
  click('Rename')
  expect((await screen.findByRole('alert')).textContent).toBe('This name is already in use')
})

it('a refused archive names the open debts', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [person()]), [PATCH]: () => failure(409, 'balance_not_zero') })
  await openPerson()
  click('Archive')
  expect((await screen.findByRole('alert')).textContent).toBe(
    'There are still open debts with this person, perhaps in both directions. Settle them first.',
  )
})

it('an archived person offers rename and unarchive only', async () => {
  let current = person({ archived: true })
  serve({
    ...signedIn,
    [LIST]: () => json(200, [current]),
    [PATCH]: () => json(200, (current = person())),
  })
  await openPerson()
  expect(within(screen.getByRole('main')).getAllByRole('button').map((b) => b.textContent)).toEqual(['Rename', 'Unarchive'])
  click('Unarchive')
  expect(await screen.findByRole('button', { name: 'Archive' })).toBeTruthy()
  expect(bodies(PATCH)).toEqual([{ archived: false }])
})

it('an unknown person is a page not found', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, [person()]) })
  renderAt('/people/nope')
  expect(await screen.findByRole('heading', { name: 'Page not found' })).toBeTruthy()
})

it.each(['/people', '/people/p1'])('shows an error when %s does not load', async (path) => {
  serve({ ...signedIn, [LIST]: () => failure(500, 'internal') })
  renderAt(path)
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
})
