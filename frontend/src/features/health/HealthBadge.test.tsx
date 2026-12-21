import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, beforeAll, expect, it, vi } from 'vitest'
import i18n from '@/i18n'
import { HealthBadge } from './HealthBadge'

// openapi-fetch captures globalThis.fetch when the client module loads, so mock it before imports.
const fetchMock = vi.hoisted(() => {
  const mock = vi.fn()
  globalThis.fetch = mock
  return mock
})

beforeAll(() => i18n.changeLanguage('en'))
afterEach(() => {
  cleanup()
  fetchMock.mockReset()
})

function renderBadge() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <HealthBadge />
    </QueryClientProvider>,
  )
}

const jsonResponse = (status: number, body: unknown) => () =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } }),
  )

it('shows connected when API is healthy', async () => {
  fetchMock.mockImplementation(jsonResponse(200, { status: 'ok', database: 'ok' }))
  renderBadge()
  expect(await screen.findByText('Server connected')).toBeTruthy()
  const request: Request = fetchMock.mock.calls[0][0]
  expect(new URL(request.url).pathname).toBe('/api/v1/health')
  expect(request.headers.get('X-Requested-With')).toBe('cashflow')
})

it('shows unavailable on 503', async () => {
  fetchMock.mockImplementation(jsonResponse(503, { status: 'degraded', database: 'unavailable' }))
  renderBadge()
  // One retry (about 1 s) happens before the error shows.
  expect(await screen.findByText('Server unavailable', {}, { timeout: 3000 })).toBeTruthy()
  expect(fetchMock).toHaveBeenCalledTimes(2)
})

it('shows unavailable on network error', async () => {
  fetchMock.mockRejectedValue(new TypeError('Failed to fetch'))
  renderBadge()
  expect(await screen.findByText('Server unavailable', {}, { timeout: 3000 })).toBeTruthy()
})
