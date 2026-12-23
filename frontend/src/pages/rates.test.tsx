import { screen } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { bodies, calls, click, json, me, renderAt, serve, type } from '@/test/app'

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2026-12-23T03:00:00Z'))
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

it('shows the rates with date and source', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/rates': () =>
      json(200, [
        { from: 'KRW', to: 'VND', rate: '19.492344', date: '2026-12-23', source: 'exchange_rate_api' },
        { from: 'CNY', to: 'KRW', rate: '199.26', date: '2026-12-20', source: 'user' },
        { from: 'USD', to: 'KRW', rate: '1337.544435', date: '2026-12-24', source: 'exchange_rate_api' },
      ]),
    'GET /api/v1/rates/own': () => json(200, []),
  })
  renderAt('/rates')
  expect(await screen.findByText('1 KRW = 19.492344 VND · Dec 23, 2026 · Exchange Rate API')).toBeTruthy()
  expect(screen.getByText('1 CNY = 199.26 KRW · Dec 20, 2026 · your rate')).toBeTruthy()
  expect(screen.getByText('1 USD = 1,337.544435 KRW · Dec 24, 2026 · Exchange Rate API · there is no earlier rate')).toBeTruthy()
})

it('saves an own rate', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/rates': () =>
      json(200, [
        { from: 'KRW', to: 'VND', rate: '19.492344', date: '2026-12-23', source: 'exchange_rate_api' },
        { from: 'CNY', to: 'KRW', rate: '199.26', date: '2026-12-23', source: 'exchange_rate_api' },
      ]),
    'GET /api/v1/rates/own': () => json(200, []),
    'PUT /api/v1/rates/own': (body) => json(200, { id: 'o1', ...(body as object) }),
  })
  renderAt('/rates')
  await screenFind('1 CNY = 199.26 KRW')

  type('Currency', 'CNY')
  type('1 CNY = … KRW', '195,5')
  click('Save')
  await vi.waitFor(() => expect(bodies('PUT /api/v1/rates/own')).toHaveLength(1))
  expect(bodies('PUT /api/v1/rates/own')[0]).toEqual({
    date: '2026-12-23',
    from: 'CNY',
    to: 'KRW',
    rate: '195.5',
  })

  type('Currency', 'VND')
  type('1 KRW = … VND', '19.5')
  click('Save')
  await vi.waitFor(() => expect(bodies('PUT /api/v1/rates/own')).toHaveLength(2))
  expect(bodies('PUT /api/v1/rates/own')[1]).toEqual({
    date: '2026-12-23',
    from: 'KRW',
    to: 'VND',
    rate: '19.5',
  })
})

it('an unclear rate is refused', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/rates': () =>
      json(200, [{ from: 'USD', to: 'KRW', rate: '1337.54', date: '2026-12-23', source: 'exchange_rate_api' }]),
    'GET /api/v1/rates/own': () => json(200, []),
  })
  renderAt('/rates')
  await screenFind('1 USD = 1,337.54 KRW')

  type('Currency', 'USD')
  for (const unclear of ['1.337', '1,337']) {
    type('1 USD = … KRW', unclear)
    click('Save')
    const message = await screenFind('1337')
    expect(message.textContent).toContain('199.26')
    expect(bodies('PUT /api/v1/rates/own')).toHaveLength(0)
  }
})

it('deletes after asking', async () => {
  let own = [{ id: 'o1', date: '2026-12-20', from: 'CNY', to: 'KRW', rate: '195.5' }]
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/rates': () => json(200, []),
    'GET /api/v1/rates/own': () => json(200, own),
    'DELETE /api/v1/rates/own/o1': () => {
      own = []
      return new Response(null, { status: 204 })
    },
  })
  const confirm = vi.spyOn(window, 'confirm')
  renderAt('/rates')
  await screenFind('1 CNY = 195.5 KRW')

  confirm.mockReturnValueOnce(false)
  click('Delete: 1 CNY = 195.5 KRW · Dec 20, 2026')
  expect(calls()).not.toContain('DELETE /api/v1/rates/own/o1')

  confirm.mockReturnValueOnce(true)
  click('Delete: 1 CNY = 195.5 KRW · Dec 20, 2026')
  await vi.waitFor(() => expect(calls()).toContain('DELETE /api/v1/rates/own/o1'))
})

it('no rates yet', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/rates': () => json(200, []),
    'GET /api/v1/rates/own': () => json(200, []),
    'PUT /api/v1/rates/own': (body) => json(200, { id: 'o1', ...(body as object) }),
  })
  renderAt('/rates')
  expect(await screenFind('No exchange rates yet')).toBeTruthy()
  type('Currency', 'VND')
  type('1 VND = … KRW', '0.05')
  click('Save')
  await vi.waitFor(() => expect(bodies('PUT /api/v1/rates/own')).toHaveLength(1))
  expect(bodies('PUT /api/v1/rates/own')[0]).toEqual({
    date: '2026-12-23',
    from: 'VND',
    to: 'KRW',
    rate: '0.05',
  })
})

it('names the provider', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/rates': () => json(200, []),
    'GET /api/v1/rates/own': () => json(200, []),
  })
  renderAt('/rates')
  const link = await screen.findByRole('link', { name: 'Rates By Exchange Rate API' })
  expect(link.getAttribute('href')).toBe('https://www.exchangerate-api.com')
})

const escape = (text: string) => new RegExp(text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
const screenFind = (text: string) => screen.findByText(escape(text))
