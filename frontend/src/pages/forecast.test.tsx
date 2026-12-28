import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { expect, it } from 'vitest'
import { bodies, calls, click, json, me, renderAt, serve, type } from '@/test/app'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']

const money = (amount_minor: number, currency = 'KRW') => ({ amount_minor, currency })

const sampleForecast: Schemas['ForecastReport'] = {
  from: '2026-12-24',
  to: '2027-01-22',
  days: 30,
  converted: null,
  currencies: [
    {
      currency: 'KRW',
      opening_cash: money(500_000),
      total_inflow: money(300_000),
      total_outflow: money(1_000_000),
      closing_cash: money(-200_000),
      lowest_cash: money(-200_000),
      lowest_on: '2027-01-05',
      first_shortfall_on: '2027-01-05',
      days: [
        {
          date: '2026-12-24',
          inflow: money(0),
          outflow: money(30_000),
          net: money(-30_000),
          closing_cash: money(470_000),
          events: [
            {
              date: '2026-12-24',
              source: 'bill',
              source_id: 'b1',
              name: 'Internet',
              direction: 'outflow',
              amount: money(30_000),
              affects_cash: true,
              overdue: true,
              original_due_on: '2026-11-01',
              account_name: 'Woori',
              category_key: 'telecom',
              note: null,
            },
          ],
        },
        {
          date: '2026-12-25',
          inflow: money(300_000),
          outflow: money(0),
          net: money(300_000),
          closing_cash: money(770_000),
          events: [
            {
              date: '2026-12-25',
              source: 'planned_item',
              source_id: 'p1',
              name: 'Salary',
              direction: 'inflow',
              amount: money(300_000),
              affects_cash: true,
              overdue: false,
              original_due_on: null,
              account_name: null,
              category_key: null,
              note: 'Monthly',
            },
            {
              date: '2026-12-25',
              source: 'bill',
              source_id: 'b2',
              name: 'Netflix',
              direction: 'outflow',
              amount: money(17_000),
              affects_cash: false,
              overdue: false,
              original_due_on: null,
              account_name: 'Card',
              category_key: 'living',
              note: null,
            },
          ],
        },
        {
          date: '2027-01-05',
          inflow: money(0),
          outflow: money(970_000),
          net: money(-970_000),
          closing_cash: money(-200_000),
          events: [
            {
              date: '2027-01-05',
              source: 'bill',
              source_id: 'b3',
              name: 'Rent',
              direction: 'outflow',
              amount: money(970_000),
              affects_cash: true,
              overdue: false,
              original_due_on: null,
              account_name: 'Woori',
              category_key: 'rent',
              note: null,
            },
          ],
        },
      ],
    },
  ],
}

const samplePlanned: Schemas['PlannedCashItemView'] = {
  id: 'p1',
  name: 'Salary',
  direction: 'inflow',
  amount: money(300_000),
  frequency: 'monthly',
  due_day: 25,
  next_on: '2026-12-25',
  ends_on: null,
  active: true,
  note: 'Monthly',
}

it('shows shortfall banner, overdue and non-cash badges, and switches horizon', async () => {
  const seenDays: string[] = []
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, [samplePlanned]),
    'GET /api/v1/reports/forecast': (_, req) => {
      const d = new URL(req.url).searchParams.get('days') ?? '30'
      seenDays.push(d)
      return json(200, { ...sampleForecast, days: Number(d) })
    },
  })
  renderAt('/reports/forecast')

  const alert = await screen.findByRole('alert')
  expect(alert.textContent).toContain('Projected cash shortfall')
  expect(alert.textContent).toContain('KRW')
  expect(screen.getByText('Overdue from Nov 1, 2026')).toBeTruthy()
  expect(screen.getByText('Card / non-cash')).toBeTruthy()

  click('60 days')
  await waitFor(() => expect(seenDays).toContain('60'))
  expect(screen.getByRole('button', { name: '60 days' }).getAttribute('aria-pressed')).toBe('true')
})

it('navigates months and filters timeline when clicking a calendar date', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, [samplePlanned]),
    'GET /api/v1/reports/forecast': () => json(200, sampleForecast),
  })
  renderAt('/reports/forecast')
  expect(await screen.findByText('Calendar')).toBeTruthy()
  const chart = screen.getByRole('img', { name: /Projected cash from/ })
  expect(chart).toBeTruthy()
  expect(chart.textContent).toContain('Jan 5, 2027')

  const prev = screen.getByRole('button', { name: 'Previous month' }) as HTMLButtonElement
  const next = screen.getByRole('button', { name: 'Next month' }) as HTMLButtonElement
  expect(prev.disabled).toBe(true)
  expect(next.disabled).toBe(false)

  fireEvent.click(next)
  expect(screen.getByText('Jan 2027')).toBeTruthy()
  expect(next.disabled).toBe(true)

  // Event-free day after Jan 5 shortfall stays highlighted in destructive style.
  expect(screen.getByRole('button', { name: 'Jan 6, 2027' }).className).toContain('border-destructive')

  fireEvent.click(screen.getByRole('button', { name: 'Jan 5, 2027' }))
  expect(screen.getByText('Showing events on Jan 5, 2027')).toBeTruthy()
  expect(screen.getByText('Rent')).toBeTruthy()
  expect(screen.queryByText('Internet')).toBeNull()

  click('Show all')
  expect(screen.getByText('Internet')).toBeTruthy()
  expect(screen.getByText('Rent')).toBeTruthy()
})

it('creates a one-off planned item hiding anchor and end date, pauses and deletes', async () => {
  const deleted: string[] = []
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, [samplePlanned]),
    'GET /api/v1/reports/forecast': () => json(200, sampleForecast),
    'POST /api/v1/planned-items': (body) =>
      json(201, {
        ...(body as object),
        id: 'p2',
        amount: money((body as Schemas['CreatePlannedItem']).amount_minor, 'KRW'),
        due_day: 29,
        active: true,
      }),
    'PUT /api/v1/planned-items/p1': (body) => json(200, { ...samplePlanned, ...(body as object) }),
    'DELETE /api/v1/planned-items/p1': () => {
      deleted.push('p1')
      return new Response(null, { status: 204 })
    },
  })
  renderAt('/reports/forecast')
  await screen.findByText('Planned cash items')

  click('Add planned item')
  expect(screen.getByLabelText('Anchor day (1–31, optional)')).toBeTruthy()
  expect(screen.getByLabelText('Ends on (optional)')).toBeTruthy()

  fireEvent.change(screen.getByLabelText('Frequency'), { target: { value: 'once' } })
  expect(screen.queryByLabelText('Anchor day (1–31, optional)')).toBeNull()
  expect(screen.queryByLabelText('Ends on (optional)')).toBeNull()

  type('Name', 'Year-end bonus')
  type('Amount', '500000')
  type('Date', '2026-12-29')
  click('Save')

  await waitFor(() =>
    expect(bodies('POST /api/v1/planned-items')[0]).toEqual({
      name: 'Year-end bonus',
      direction: 'inflow',
      amount_minor: 500000,
      currency: 'KRW',
      frequency: 'once',
      due_day: null,
      next_on: '2026-12-29',
      ends_on: null,
      note: null,
    }),
  )

  click('Pause')
  await waitFor(() =>
    expect(bodies('PUT /api/v1/planned-items/p1')[0]).toMatchObject({
      name: 'Salary',
      active: false,
    }),
  )

  click('Delete')
  click('Confirm delete')
  await waitFor(() => expect(deleted).toEqual(['p1']))
})

it('edits an active planned item and resumes a paused one', async () => {
  const pausedItem: Schemas['PlannedCashItemView'] = {
    ...samplePlanned,
    id: 'p_paused',
    name: 'Paused bonus',
    active: false,
  }
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, [samplePlanned, pausedItem]),
    'GET /api/v1/reports/forecast': () => json(200, sampleForecast),
    'PUT /api/v1/planned-items/p1': (body) => json(200, { ...samplePlanned, ...(body as object) }),
    'PUT /api/v1/planned-items/p_paused': (body) => json(200, { ...pausedItem, ...(body as object) }),
  })
  renderAt('/reports/forecast')
  const [editButton] = await screen.findAllByRole('button', { name: 'Edit' })
  fireEvent.click(editButton!)
  type('Name', 'Main salary')
  type('Amount', '350000')
  click('Save')
  await waitFor(() =>
    expect(bodies('PUT /api/v1/planned-items/p1')[0]).toMatchObject({
      name: 'Main salary',
      amount_minor: 350000,
      active: true,
    }),
  )

  fireEvent.click(await screen.findByText('Paused items'))
  click('Resume')
  await waitFor(() =>
    expect(bodies('PUT /api/v1/planned-items/p_paused')[0]).toMatchObject({
      name: 'Paused bonus',
      active: true,
    }),
  )
})

it('renders converted summary for multi-currency and switches active currency', async () => {
  const multi: Schemas['ForecastReport'] = {
    from: '2026-12-24',
    to: '2027-01-22',
    days: 30,
    converted: {
      opening_cash: money(1_500_000, 'KRW'),
      total_inflow: money(0, 'KRW'),
      total_outflow: money(100_000, 'KRW'),
      closing_cash: money(1_400_000, 'KRW'),
      lowest_cash: money(1_400_000, 'KRW'),
      lowest_on: '2026-12-26',
      first_shortfall_on: null,
      rates: [{ from: 'USD', to: 'KRW', rate: '1300', date: '2026-12-24', source: 'exchange_rate_api' }],
    },
    currencies: [
      {
        currency: 'KRW',
        opening_cash: money(1_000_000, 'KRW'),
        total_inflow: money(0, 'KRW'),
        total_outflow: money(0, 'KRW'),
        closing_cash: money(1_000_000, 'KRW'),
        lowest_cash: money(1_000_000, 'KRW'),
        lowest_on: '2026-12-24',
        first_shortfall_on: null,
        days: [],
      },
      {
        currency: 'USD',
        opening_cash: money(38500, 'USD'),
        total_inflow: money(0, 'USD'),
        total_outflow: money(7700, 'USD'),
        closing_cash: money(30800, 'USD'),
        lowest_cash: money(30800, 'USD'),
        lowest_on: '2026-12-26',
        first_shortfall_on: null,
        days: [
          {
            date: '2026-12-26',
            inflow: money(0, 'USD'),
            outflow: money(7700, 'USD'),
            net: money(-7700, 'USD'),
            closing_cash: money(30800, 'USD'),
            events: [
              {
                date: '2026-12-26',
                source: 'planned_item',
                source_id: 'u1',
                name: 'Cloud bill',
                direction: 'outflow',
                amount: money(7700, 'USD'),
                affects_cash: true,
                overdue: false,
                original_due_on: null,
                account_name: null,
                category_key: null,
                note: null,
              },
            ],
          },
        ],
      },
    ],
  }
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, []),
    'GET /api/v1/reports/forecast': () => json(200, multi),
  })
  renderAt('/reports/forecast')

  const heading = await screen.findByRole('heading', { name: 'Total in KRW' })
  expect(within(heading.closest('section')!).getByText('₩1,500,000')).toBeTruthy()

  click('USD')
  expect(screen.getByText('Cloud bill')).toBeTruthy()
})

it('shows missing rate notice when foreign currency lacks fx rate', async () => {
  const noFx: Schemas['ForecastReport'] = {
    from: '2026-12-24',
    to: '2027-01-22',
    days: 30,
    converted: null,
    currencies: [
      {
        currency: 'USD',
        opening_cash: money(10000, 'USD'),
        total_inflow: money(0, 'USD'),
        total_outflow: money(0, 'USD'),
        closing_cash: money(10000, 'USD'),
        lowest_cash: money(10000, 'USD'),
        lowest_on: '2026-12-24',
        first_shortfall_on: null,
        days: [],
      },
    ],
  }
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, []),
    'GET /api/v1/reports/forecast': () => json(200, noFx),
  })
  renderAt('/reports/forecast')
  expect(await screen.findByText(/There is no exchange rate yet/)).toBeTruthy()
})

it('shows empty state and handles load error', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, []),
    'GET /api/v1/reports/forecast': () =>
      json(200, { from: '2026-12-24', to: '2027-01-22', days: 30, currencies: [], converted: null }),
  })
  renderAt('/reports/forecast')
  expect(await screen.findByText('No cash accounts, recurring bills, or planned items yet.')).toBeTruthy()
  expect(screen.getByText('No planned cash items yet.')).toBeTruthy()

  expect(calls().some((c) => c === 'GET /api/v1/reports/forecast')).toBe(true)
})

it('shows generic error when forecast request fails', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/planned-items': () => json(200, []),
    'GET /api/v1/reports/forecast': () => json(500, { error: { code: 'internal', message: '' } }),
  })
  renderAt('/reports/forecast')
  expect(await screen.findByText('Something went wrong. Please try again.')).toBeTruthy()
})
