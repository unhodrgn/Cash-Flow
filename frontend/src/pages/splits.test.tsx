import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { expect, it } from 'vitest'
import { safeNextPath } from '@/features/auth/safeNextPath'
import { account, bodies, calls, click, json, me, person, renderAt, serve, type } from '@/test/app'

const accounts = [
  account({ id: 'a1', name: 'Woori', kind: 'bank', currency: 'KRW', balance: { amount_minor: 100000, currency: 'KRW' } }),
  account({ id: 'a_usd', name: 'UsdBank', kind: 'bank', currency: 'USD', balance: { amount_minor: 5000, currency: 'USD' } }),
]
const categories = [
  { key: 'living', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'food', kind: 'expense', parent_key: 'living', name: null, archived: false },
  { key: 'uncategorised', kind: 'expense', parent_key: null, name: null, archived: false },
]

function baseHandlers(extra: Record<string, (body: unknown, req: Request) => Response> = {}) {
  return {
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, accounts),
    'GET /api/v1/counterparties': () => json(200, [person({ id: 'p1', name: 'Minh', linked_display_name: null })]),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/entries': () => json(200, { items: [] }),
    'GET /api/v1/splits': () => json(200, { incoming: [], outgoing: [], pending_count: 0 }),
    ...extra,
  }
}

it('safeNextPath allows only single-leading-slash relative paths', () => {
  expect(safeNextPath('/people/link?code=abc')).toBe('/people/link?code=abc')
  expect(safeNextPath('/splits')).toBe('/splits')
  for (const bad of [null, '', 'https://evil.test', 'http://evil.test', '//evil.test', '/\\evil.test']) {
    expect(safeNextPath(bad)).toBe('/')
  }
})

it('redirects signed-out user through login back to /people/link?code=abc123', async () => {
  let signedIn = false
  serve(
    baseHandlers({
      'GET /api/v1/me': () =>
        signedIn ? json(200, { ...me, locale: 'en' }) : json(401, { error: { code: 'unauthenticated' } }),
      'POST /api/v1/auth/login': () => {
        signedIn = true
        return json(200, { ...me, locale: 'en' })
      },
      'GET /api/v1/counterparties/link-invites/abc123': () =>
        json(200, { sender_display_name: 'Long', expires_at: '2026-12-31T00:00:00Z' }),
    }),
  )

  renderAt('/people/link?code=abc123')
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
  type('Email', 'minh@example.com')
  type('Password', 'correct horse battery')
  click('Log in')

  expect(await screen.findByText('Long wants to link ledgers with you.')).toBeTruthy()
  expect(calls()).toContain('GET /api/v1/counterparties/link-invites/abc123')
})

it('PersonPage creates a link invite and confirms unlink when linked', async () => {
  const code = 'a'.repeat(64)
  serve(
    baseHandlers({
      'POST /api/v1/counterparties/p1/link-invite': () =>
        json(201, { code, expires_at: '2026-12-31T00:00:00Z' }),
    }),
  )
  renderAt('/people/p1')
  click(await screen.findByRole('button', { name: 'Create link invite' }).then((b) => b.textContent!))
  const linkInput = (await screen.findByLabelText('Link Cash Flow account')) as HTMLInputElement
  expect(linkInput.value).toContain(`/people/link?code=${code}`)
  cleanup()

  serve(
    baseHandlers({
      'GET /api/v1/counterparties': () =>
        json(200, [person({ id: 'p1', name: 'Minh', linked_display_name: 'Minh' })]),
      'DELETE /api/v1/counterparties/p1/link': () => new Response(null, { status: 204 }),
    }),
  )
  renderAt('/people/p1')
  expect(await screen.findByText('Linked with Minh')).toBeTruthy()
  click('Unlink')
  click('Confirm unlink')
  await waitFor(() => expect(calls()).toContain('DELETE /api/v1/counterparties/p1/link'))
})

it('LinkPersonPage accepts invite with existing or new counterparty', async () => {
  serve(
    baseHandlers({
      'GET /api/v1/counterparties/link-invites/code1': () =>
        json(200, { sender_display_name: 'Long', expires_at: '2026-12-31T00:00:00Z' }),
      'POST /api/v1/counterparties/link-invites/code1/accept': () =>
        json(200, person({ id: 'p2', name: 'Long', linked_display_name: 'Long' })),
    }),
  )
  renderAt('/people/link?code=code1')
  expect(await screen.findByText('Long wants to link ledgers with you.')).toBeTruthy()
  click('Confirm link')
  await waitFor(() =>
    expect(bodies('POST /api/v1/counterparties/link-invites/code1/accept')).toEqual([
      { new_name: 'Long' },
    ]),
  )
  cleanup()

  serve(
    baseHandlers({
      'GET /api/v1/counterparties/link-invites/code2': () =>
        json(200, { sender_display_name: 'Long', expires_at: '2026-12-31T00:00:00Z' }),
      'POST /api/v1/counterparties/link-invites/code2/accept': () =>
        json(200, person({ id: 'p1', name: 'Minh', linked_display_name: 'Long' })),
    }),
  )
  renderAt('/people/link?code=code2')
  expect(await screen.findByText('Long wants to link ledgers with you.')).toBeTruthy()
  fireEvent.change(screen.getByLabelText('Match with an existing person'), { target: { value: 'p1' } })
  click('Confirm link')
  await waitFor(() =>
    expect(bodies('POST /api/v1/counterparties/link-invites/code2/accept')).toEqual([
      { counterparty_id: 'p1' },
    ]),
  )
})

it('SplitsPage handles pending accept, account pick, currency change update, and sender void', async () => {
  const proposals = [
    {
      id: 's1',
      direction: 'incoming',
      status: 'pending',
      version: 1,
      proposed_kind: 'expense_paid_by_friend',
      occurred_on: '2026-12-24',
      description: 'BBQ',
      amount: { amount_minor: 30000, currency: 'KRW' },
      peer_display_name: 'Long',
      counterparty_id: 'p1',
      entry_id: null,
      recipient_entry_void: false,
      needs_account_pick: false,
      updated_at: '2026-12-24T01:00:00Z',
    },
    {
      id: 's2',
      direction: 'incoming',
      status: 'pending',
      version: 1,
      proposed_kind: 'collect',
      occurred_on: '2026-12-24',
      description: 'Payback',
      amount: { amount_minor: 20000, currency: 'KRW' },
      peer_display_name: 'Long',
      counterparty_id: 'p1',
      entry_id: null,
      recipient_entry_void: false,
      needs_account_pick: true,
      updated_at: '2026-12-24T00:50:00Z',
    },
    {
      id: 's3',
      direction: 'incoming',
      status: 'sender_updated',
      version: 2,
      proposed_kind: 'borrow',
      occurred_on: '2026-12-24',
      description: 'USD Loan',
      amount: { amount_minor: 2500, currency: 'USD' },
      peer_display_name: 'Long',
      counterparty_id: 'p1',
      entry_id: 'e3',
      recipient_entry_void: false,
      needs_account_pick: true,
      updated_at: '2026-12-24T00:40:00Z',
    },
    {
      id: 's4',
      direction: 'incoming',
      status: 'sender_voided',
      version: 1,
      proposed_kind: 'expense_paid_by_friend',
      occurred_on: '2026-12-20',
      description: 'Cancelled Lunch',
      amount: { amount_minor: 10000, currency: 'KRW' },
      peer_display_name: 'Long',
      counterparty_id: 'p1',
      entry_id: 'e4',
      recipient_entry_void: false,
      needs_account_pick: false,
      updated_at: '2026-12-24T00:30:00Z',
    },
  ]

  serve(
    baseHandlers({
      'GET /api/v1/splits': () => json(200, { incoming: proposals, outgoing: [], pending_count: 4 }),
      'POST /api/v1/splits/s1/accept': () => json(200, { ...proposals[0], status: 'accepted', entry_id: 'e1' }),
      'POST /api/v1/splits/s2/accept': () => json(200, { ...proposals[1], status: 'accepted', entry_id: 'e2' }),
      'POST /api/v1/splits/s3/accept': () => json(200, { ...proposals[2], status: 'accepted', entry_id: 'e3' }),
      'POST /api/v1/splits/s4/apply-void': () => json(200, { ...proposals[3], status: 'cancelled' }),
      'POST /api/v1/splits/s4/decline': () => json(200, { ...proposals[3], status: 'accepted' }),
    }),
  )

  renderAt('/splits')
  await screen.findByText('BBQ', { exact: false })

  // 1. Accept pending expense with Food category.
  fireEvent.change(screen.getByLabelText('Category'), { target: { value: 'food' } })
  const acceptBtns = screen.getAllByRole('button', { name: 'Accept' }) as HTMLButtonElement[]
  expect(acceptBtns[0].disabled).toBe(false)
  expect(acceptBtns[1].disabled).toBe(true) // needs matching KRW account
  acceptBtns[0].click()
  await waitFor(() => expect(bodies('POST /api/v1/splits/s1/accept')).toEqual([{ category: 'food' }]))

  // 2. Accept pending collect with Woori (KRW).
  const accountSelects = screen.getAllByLabelText('Account') as HTMLSelectElement[]
  fireEvent.change(accountSelects[0], { target: { value: 'a1' } })
  expect(acceptBtns[1].disabled).toBe(false)
  acceptBtns[1].click()
  await waitFor(() => expect(bodies('POST /api/v1/splits/s2/accept')).toEqual([{ account_id: 'a1' }]))

  // 3. Apply update for USD loan with UsdBank (USD).
  const applyBtn = screen.getByRole('button', { name: 'Apply update' }) as HTMLButtonElement
  expect(applyBtn.disabled).toBe(true)
  fireEvent.change(accountSelects[1], { target: { value: 'a_usd' } })
  expect(applyBtn.disabled).toBe(false)
  applyBtn.click()
  await waitFor(() => expect(bodies('POST /api/v1/splits/s3/accept')).toEqual([{ account_id: 'a_usd' }]))

  // 4. Void my copy and Keep mine on sender_voided.
  click('Void my copy')
  await waitFor(() => expect(calls()).toContain('POST /api/v1/splits/s4/apply-void'))
  const keepBtns = screen.getAllByRole('button', { name: 'Keep mine' })
  keepBtns[keepBtns.length - 1].click()
  await waitFor(() => expect(calls()).toContain('POST /api/v1/splits/s4/decline'))
})

it('NotificationsPage renders split alerts and routes clicks to /splits', async () => {
  serve(
    baseHandlers({
      'GET /api/v1/notifications': () =>
        json(200, {
          unread_count: 3,
          items: [
            {
              id: 'ns1',
              read_at: null,
              created_at: '2026-12-24T01:00:00Z',
              payload: {
                kind: 'split_received',
                proposal_id: 's1',
                version: 1,
                sender_name: 'Long',
                proposed_kind: 'expense_paid_by_friend',
                description: 'BBQ',
                amount: { amount_minor: 30000, currency: 'KRW' },
                occurred_on: '2026-12-24',
              },
            },
            {
              id: 'ns2',
              read_at: null,
              created_at: '2026-12-24T00:50:00Z',
              payload: {
                kind: 'split_updated',
                proposal_id: 's2',
                version: 2,
                sender_name: 'Long',
                proposed_kind: 'borrow',
                description: 'Rent',
                amount: { amount_minor: 50000, currency: 'KRW' },
                occurred_on: '2026-12-24',
              },
            },
            {
              id: 'ns3',
              read_at: null,
              created_at: '2026-12-24T00:40:00Z',
              payload: {
                kind: 'split_voided',
                proposal_id: 's3',
                sender_name: 'Long',
                description: 'Coffee',
                amount: { amount_minor: 5000, currency: 'KRW' },
              },
            },
          ],
        }),
      'POST /api/v1/notifications/ns1/read': () =>
        json(200, {
          id: 'ns1',
          read_at: '2026-12-24T01:05:00Z',
          created_at: '2026-12-24T01:00:00Z',
          payload: {
            kind: 'split_received',
            proposal_id: 's1',
            version: 1,
            sender_name: 'Long',
            proposed_kind: 'expense_paid_by_friend',
            description: 'BBQ',
            amount: { amount_minor: 30000, currency: 'KRW' },
            occurred_on: '2026-12-24',
          },
        }),
    }),
  )

  renderAt('/notifications')
  const item = await screen.findByText(/Long shared Shared bill: BBQ \(₩30,000\)/)
  expect(screen.getByText(/Long updated Borrowed from friend: Rent \(₩50,000\)/)).toBeTruthy()
  expect(screen.getByText(/Long deleted shared entry: Coffee \(₩5,000\)/)).toBeTruthy()

  item.click()
  await waitFor(() => expect(calls()).toContain('POST /api/v1/notifications/ns1/read'))
  expect(await screen.findByRole('heading', { name: 'Shared splits' })).toBeTruthy()
})

it('LinkPersonPage lets user clear the suggested name completely and type a custom name', async () => {
  serve(
    baseHandlers({
      'GET /api/v1/counterparties/link-invites/code3': () =>
        json(200, { sender_display_name: 'Long', expires_at: '2026-12-31T00:00:00Z' }),
      'POST /api/v1/counterparties/link-invites/code3/accept': () =>
        json(200, person({ id: 'p3', name: 'Anh Long', linked_display_name: 'Long' })),
    }),
  )
  renderAt('/people/link?code=code3')
  const nameInput = (await screen.findByLabelText('Name in your ledger')) as HTMLInputElement
  expect(nameInput.value).toBe('Long')

  fireEvent.change(nameInput, { target: { value: '' } })
  expect(nameInput.value).toBe('')
  expect((screen.getByRole('button', { name: 'Confirm link' }) as HTMLButtonElement).disabled).toBe(true)

  fireEvent.change(nameInput, { target: { value: 'Anh Long' } })
  click('Confirm link')
  await waitFor(() =>
    expect(bodies('POST /api/v1/counterparties/link-invites/code3/accept')).toEqual([
      { new_name: 'Anh Long' },
    ]),
  )
})

it('SplitsPage shows Keep current category on sender_updated expense proposals', async () => {
  serve(
    baseHandlers({
      'GET /api/v1/splits': () =>
        json(200, {
          incoming: [
            {
              id: 'su1',
              direction: 'incoming',
              status: 'sender_updated',
              version: 2,
              proposed_kind: 'expense_paid_by_friend',
              occurred_on: '2026-12-24',
              description: 'Edited Dinner',
              amount: { amount_minor: 35000, currency: 'KRW' },
              peer_display_name: 'Long',
              counterparty_id: 'p1',
              entry_id: 'e1',
              recipient_entry_void: false,
              needs_account_pick: false,
              updated_at: '2026-12-24T01:00:00Z',
            },
          ],
          outgoing: [],
          pending_count: 1,
        }),
    }),
  )
  renderAt('/splits')
  expect(await screen.findByRole('option', { name: 'Keep current category' })).toBeTruthy()
})
