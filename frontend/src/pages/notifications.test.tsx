import { fireEvent, screen, waitFor } from '@testing-library/react'
import { expect, it } from 'vitest'
import { todayIn } from '@/features/ledger/date'
import { calls, click, json, me, renderAt, serve } from '@/test/app'

const today = todayIn(me.timezone)

const categories = [
  { key: 'living', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'rent', kind: 'expense', parent_key: null, name: null, archived: false },
]

const allKinds = [
  {
    id: 'n1',
    read_at: null,
    created_at: '2026-12-24T01:00:00Z',
    payload: {
      kind: 'bill_due',
      bill_id: 'b1',
      bill_name: 'Internet',
      due_on: today,
      amount: { amount_minor: 30000, currency: 'KRW' },
      days_until_due: 0,
    },
  },
  {
    id: 'n2',
    read_at: null,
    created_at: '2026-12-24T00:50:00Z',
    payload: {
      kind: 'bill_overdue',
      bill_id: 'b2',
      bill_name: 'Rent',
      due_on: '2026-12-20',
      amount: { amount_minor: 500000, currency: 'KRW' },
    },
  },
  {
    id: 'n3',
    read_at: null,
    created_at: '2026-12-24T00:40:00Z',
    payload: {
      kind: 'budget_warning',
      category_key: 'living',
      month: '2026-12',
      budget: { amount_minor: 300000, currency: 'KRW' },
      spent: { amount_minor: 255000, currency: 'KRW' },
      used_percent: 85,
    },
  },
  {
    id: 'n4',
    read_at: '2026-12-23T12:00:00Z',
    created_at: '2026-12-24T00:30:00Z',
    payload: {
      kind: 'budget_exceeded',
      category_key: 'rent',
      month: '2026-12',
      budget: { amount_minor: 500000, currency: 'KRW' },
      spent: { amount_minor: 520000, currency: 'KRW' },
      over: { amount_minor: 20000, currency: 'KRW' },
      used_percent: 104,
    },
  },
  {
    id: 'n5',
    read_at: null,
    created_at: '2026-12-24T00:20:00Z',
    payload: {
      kind: 'daily_reminder',
      date: '2026-12-24',
    },
  },
]

it('renders all 5 notification kinds localized', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/notifications': () => json(200, { unread_count: 4, items: allKinds }),
  })
  renderAt('/notifications')
  expect(await screen.findByText(/"Internet" \(₩30,000\) is due today/)).toBeTruthy()
  expect(screen.getByText(/"Rent" \(₩500,000\) was due on/)).toBeTruthy()
  expect(await screen.findByText(/Living costs reached 85% of your Dec 2026 budget \(₩255,000 \/ ₩300,000\)/)).toBeTruthy()
  expect(screen.getByText(/Rent is over your Dec 2026 budget by ₩20,000 \(₩520,000 \/ ₩500,000\)/)).toBeTruthy()
  expect(screen.getByText(/Don't forget to log your spending for/)).toBeTruthy()
})

it('bell shows unread count and caps at 99+', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/notifications': () => json(200, { unread_count: 120, items: [] }),
  })
  renderAt('/settings')
  expect((await screen.findByTestId('unread-badge')).textContent).toBe('99+')
})

it('clicking unread notification marks read and navigates to target', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/notifications': () => json(200, { unread_count: 1, items: [allKinds[2]] }),
    'POST /api/v1/notifications/n3/read': () => json(200, { ...allKinds[2], read_at: '2026-12-24T02:00:00Z' }),
    'GET /api/v1/budgets': () => json(200, { month: '2026-12', currencies: [] }),
  })
  renderAt('/notifications')
  fireEvent.click(await screen.findByText(/Living costs reached 85%/))
  await waitFor(() => expect(calls()).toContain('POST /api/v1/notifications/n3/read'))
  expect(await screen.findByRole('heading', { name: 'Set budget' })).toBeTruthy()
})

it('mark all read clears unread count', async () => {
  let cleared = false
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/notifications': () => json(200, { unread_count: cleared ? 0 : 1, items: [{ ...allKinds[4], read_at: cleared ? '2026-12-24T02:00:00Z' : null }] }),
    'POST /api/v1/notifications/read-all': () => {
      cleared = true
      return new Response(null, { status: 204 })
    },
  })
  renderAt('/notifications')
  expect((await screen.findByTestId('unread-badge')).textContent).toBe('1')
  click('Mark all as read')
  await waitFor(() => expect(calls()).toContain('POST /api/v1/notifications/read-all'))
  await waitFor(() => expect(screen.queryByTestId('unread-badge')).toBeNull())
})

it('shows empty state and link to settings', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/notifications': () => json(200, { unread_count: 0, items: [] }),
  })
  renderAt('/notifications')
  expect(await screen.findByText("You're all caught up")).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Reminder settings' }).getAttribute('href')).toBe('/settings')
})

it('computes bill_due countdown from due_on and today instead of stale days_until_due', async () => {
  const stale = {
    ...allKinds[0],
    payload: {
      ...allKinds[0].payload,
      due_on: today,
      days_until_due: 3,
    },
  }
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/notifications': () => json(200, { unread_count: 1, items: [stale] }),
  })
  renderAt('/notifications')
  expect(await screen.findByText(/"Internet" \(₩30,000\) is due today/)).toBeTruthy()
  expect(screen.queryByText(/due in 3 days/)).toBeNull()
})
