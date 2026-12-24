import { fireEvent, screen, waitFor } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import { bodies, calls, click, json, me, renderAt, serve, type } from '@/test/app'

const categories = [
  { key: 'living', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'food', kind: 'expense', parent_key: 'living', name: null, archived: false },
  { key: 'rent', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'medical', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'uncategorised', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'fees_interest', kind: 'expense', parent_key: null, name: null, archived: false },
]

const sampleReport = {
  month: '2026-12',
  currencies: [
    {
      currency: 'KRW',
      total_budget: { amount_minor: 300000, currency: 'KRW' },
      total_spent: { amount_minor: 380000, currency: 'KRW' },
      total_remaining: { amount_minor: -80000, currency: 'KRW' },
      total_used_percent: 126,
      items: [
        {
          category_key: 'living',
          budget: { amount_minor: 300000, currency: 'KRW' },
          effective_month: '2026-12',
          spent: { amount_minor: 350000, currency: 'KRW' },
          own: { amount_minor: 50000, currency: 'KRW' },
          children: [{ key: 'food', total: { amount_minor: 300000, currency: 'KRW' } }],
          remaining: { amount_minor: -50000, currency: 'KRW' },
          used_percent: 116,
          status: 'over',
        },
        {
          category_key: 'medical',
          budget: null,
          effective_month: null,
          spent: { amount_minor: 30000, currency: 'KRW' },
          own: { amount_minor: 30000, currency: 'KRW' },
          children: [],
          remaining: null,
          used_percent: null,
          status: 'unbudgeted',
        },
      ],
    },
  ],
}

it('renders budgeted and unbudgeted categories without misleading percent', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/budgets': () => json(200, sampleReport),
  })
  renderAt('/reports/budgets')
  expect(await screen.findByText('No budget set')).toBeTruthy()
  expect(screen.getByText('Over by ₩50,000')).toBeTruthy()
  expect(screen.getByText('116%')).toBeTruthy()
  expect(screen.queryByText('NaN%')).toBeNull()
})

it('expands parent category children and links to entries', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/budgets': () => json(200, sampleReport),
  })
  renderAt('/reports/budgets?month=2026-12')
  const summary = await screen.findByText('Inside Living costs')
  fireEvent.click(summary)
  const foodLink = await screen.findByRole('link', { name: '₩300,000' })
  expect(foodLink.getAttribute('href')).toContain('category=food')
  expect(foodLink.getAttribute('href')).toContain('currency=KRW')
})

it('sets edits and clears a budget', async () => {
  const deletedUrls: string[] = []
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/budgets': () => json(200, sampleReport),
    'PUT /api/v1/budgets': () => json(200, sampleReport.currencies[0].items[0]),
    'DELETE /api/v1/budgets': (_body, req) => {
      deletedUrls.push(req.url)
      return new Response(null, { status: 204 })
    },
  })
  renderAt('/reports/budgets?month=2026-12')
  await screen.findByText('No budget set')

  type('Category', 'rent')
  type('Monthly limit', '500000')
  click('Save budget')
  await waitFor(() =>
    expect(bodies('PUT /api/v1/budgets')).toEqual([
      { category_key: 'rent', currency: 'KRW', month: '2026-12', amount_minor: 500000 },
    ]),
  )

  click('Edit')
  expect((screen.getByLabelText('Monthly limit') as HTMLInputElement).value).toBe('300000')

  click('Clear')
  await waitFor(() => expect(deletedUrls.length).toBe(1))
  expect(deletedUrls[0]).toContain('category_key=living')
  expect(deletedUrls[0]).toContain('currency=KRW')
  expect(deletedUrls[0]).toContain('month=2026-12')
})

it('respects month query parameter including future months', async () => {
  const seenMonths: string[] = []
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/budgets': (_body, req) => {
      const m = new URL(req.url).searchParams.get('month') ?? ''
      seenMonths.push(m)
      return json(200, { month: m, currencies: [] })
    },
  })
  renderAt('/reports/budgets?month=2027-03')
  await waitFor(() => expect(seenMonths).toContain('2027-03'))
  expect(screen.getByRole('button', { name: 'Later month' }).hasAttribute('disabled')).toBe(false)
  expect(calls()).toContain('GET /api/v1/budgets')
  vi.restoreAllMocks()
})

it('hides Set budget for ineligible rows and Edit for archived budgeted categories', async () => {
  const catsWithArchived = [
    ...categories,
    { key: 'c_old', kind: 'expense', parent_key: null, name: 'Old hobby', archived: true },
  ]
  const report = {
    month: '2026-12',
    currencies: [
      {
        currency: 'KRW',
        total_budget: { amount_minor: 100000, currency: 'KRW' },
        total_spent: { amount_minor: 20000, currency: 'KRW' },
        total_remaining: { amount_minor: 80000, currency: 'KRW' },
        total_used_percent: 20,
        items: [
          {
            category_key: 'c_old',
            budget: { amount_minor: 100000, currency: 'KRW' },
            effective_month: '2026-10',
            spent: { amount_minor: 10000, currency: 'KRW' },
            own: { amount_minor: 10000, currency: 'KRW' },
            children: [],
            remaining: { amount_minor: 90000, currency: 'KRW' },
            used_percent: 10,
            status: 'ok',
          },
          {
            category_key: 'uncategorised',
            budget: null,
            effective_month: null,
            spent: { amount_minor: 10000, currency: 'KRW' },
            own: { amount_minor: 10000, currency: 'KRW' },
            children: [],
            remaining: null,
            used_percent: null,
            status: 'unbudgeted',
          },
        ],
      },
    ],
  }
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/categories': () => json(200, catsWithArchived),
    'GET /api/v1/budgets': () => json(200, report),
  })
  renderAt('/reports/budgets?month=2026-12')
  expect(await screen.findByText('Old hobby')).toBeTruthy()
  expect(screen.getByText('No budget set')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
  expect(screen.getByRole('button', { name: 'Clear' })).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Set budget' })).toBeNull()
})
