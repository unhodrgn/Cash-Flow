import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import { account, bodies, click, idempotencyKeys, json, me, renderAt, serve, type } from '@/test/app'

const categories = [
  { key: 'rent', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'telecom', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'uncategorised', kind: 'expense', parent_key: null, name: null, archived: false },
]

const shinhan = account({ id: 'a1', name: 'Shinhan', kind: 'bank', currency: 'KRW', balance: { amount_minor: 1000000, currency: 'KRW' } })

const activeBill = {
  id: 'b1',
  name: 'Mobile',
  category_key: 'telecom',
  account_id: 'a1',
  amount: { amount_minor: 45000, currency: 'KRW' },
  frequency: 'monthly' as const,
  due_day: 15,
  next_due_on: '2026-12-25',
  remind_days_before: 3,
  active: true,
  note: null,
  days_until_due: 1,
  due_state: 'due_soon' as const,
  last_occurrence: null,
}

it('creates edits pauses and deletes a recurring bill', async () => {
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(true)
  const deleted: string[] = []
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, [shinhan]),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/bills': () => json(200, [activeBill]),
    'POST /api/v1/bills': () => json(201, { ...activeBill, id: 'b2', name: 'Rent' }),
    'PUT /api/v1/bills/b1': (body) => json(200, { ...activeBill, ...(body as object) }),
    'DELETE /api/v1/bills/b1': () => {
      deleted.push('b1')
      return new Response(null, { status: 204 })
    },
  })
  renderAt('/bills')
  expect(await screen.findByText('Mobile')).toBeTruthy()

  click('Add bill')
  type('Name', 'Rent')
  type('Amount', '500000')
  type('Next due date', '2027-01-01')
  click('Save')
  await waitFor(() =>
    expect(bodies('POST /api/v1/bills')[0]).toMatchObject({
      name: 'Rent',
      amount_minor: 500000,
      currency: 'KRW',
      frequency: 'monthly',
      next_due_on: '2027-01-01',
    }),
  )

  click('Pause')
  await waitFor(() =>
    expect(bodies('PUT /api/v1/bills/b1')[0]).toMatchObject({
      name: 'Mobile',
      active: false,
    }),
  )

  click('Delete')
  await waitFor(() => expect(deleted).toEqual(['b1']))
  confirm.mockRestore()
})

it('records payment with fluctuating amount and idempotency key', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, [shinhan]),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/bills': () => json(200, [activeBill]),
    'POST /api/v1/bills/b1/pay': () =>
      json(201, {
        bill: { ...activeBill, next_due_on: '2027-01-15', due_state: 'upcoming' },
        entry: { id: 'e1', type: 'expense', occurred_on: '2026-12-24', description: 'Mobile dec', status: 'confirmed', postings: [], event: null },
      }),
  })
  renderAt('/bills')
  click(await screen.findByRole('button', { name: 'Record payment' }).then((b) => b.textContent!))
  type('Amount', '52000')
  type('Description', 'Mobile dec')
  click('Confirm payment')

  await waitFor(() =>
    expect(bodies('POST /api/v1/bills/b1/pay')[0]).toMatchObject({
      amount_minor: 52000,
      account_id: 'a1',
      description: 'Mobile dec',
    }),
  )
  expect(idempotencyKeys('POST /api/v1/bills/b1/pay')[0]).toBeTruthy()
})

it('skips a bill cycle', async () => {
  let skipped = false
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, [shinhan]),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/bills': () => json(200, [activeBill]),
    'POST /api/v1/bills/b1/skip': () => {
      skipped = true
      return json(200, { ...activeBill, next_due_on: '2027-01-15', due_state: 'upcoming' })
    },
  })
  renderAt('/bills')
  await screen.findByText('Mobile')
  fireEvent.click(screen.getByRole('button', { name: 'Skip cycle' }))
  await waitFor(() => expect(skipped).toBe(true))
})

it('the entries page shows overdue and due-soon bills, but not above the figure of a report', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, [shinhan]),
    'GET /api/v1/bills': () =>
      json(200, [
        { ...activeBill, id: 'b1', name: 'Rent', due_state: 'overdue' },
        { ...activeBill, id: 'b2', name: 'Phone', due_state: 'due_soon' },
        { ...activeBill, id: 'b3', name: 'Later', due_state: 'upcoming' },
      ]),
  })
  renderAt('/entries')
  expect(await screen.findByText('Upcoming bills')).toBeTruthy()
  expect(screen.getByText(/Rent · Overdue/)).toBeTruthy()
  expect(screen.getByText(/Phone · Due soon/)).toBeTruthy()
  expect(screen.queryByText(/Later/)).toBeNull()
  expect(screen.getByRole('link', { name: 'Manage bills' }).getAttribute('href')).toBe('/bills')
  cleanup()
  renderAt('/entries?category=telecom&currency=KRW&from=2026-12-01&to=2026-12-31')
  await screen.findByText('No entries')
  expect(screen.queryByText('Upcoming bills')).toBeNull()
})

it('pay form clears an archived default account and requires picking an open one', async () => {
  const archivedCard = account({ id: 'a_old', name: 'Old card', kind: 'credit_card', currency: 'KRW', archived: true })
  const billWithArchived = { ...activeBill, account_id: 'a_old' }
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, [archivedCard, shinhan]),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/bills': () => json(200, [billWithArchived]),
  })
  renderAt('/bills')
  click(await screen.findByRole('button', { name: 'Record payment' }).then((b) => b.textContent!))
  expect((screen.getByLabelText('Account') as HTMLSelectElement).value).toBe('')
  click('Confirm payment')
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(bodies('POST /api/v1/bills/b1/pay')).toEqual([])
})
