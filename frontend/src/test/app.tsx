// First: openapi-fetch keeps the `fetch` it finds when the client module loads.
import { fetchMock } from './fetchMock'
import './pages'
import { cleanup, configure, fireEvent, render, screen, within } from '@testing-library/react'
import { RouterProvider, createMemoryRouter } from 'react-router'
import { afterEach, beforeEach } from 'vitest'
import { routes } from '@/app/routes'
import i18n from '@/i18n'
import type { components } from '@/lib/api/schema'
import { ThemeProvider } from '@/theme/ThemeProvider'

// One second, the default, is too short on a busy machine such as a CI runner.
configure({ asyncUtilTimeout: 4000 })

type Handler = (body: unknown, req: Request) => Response | Promise<Response>

export const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })

export const failure = (status: number, code: string, fields?: Record<string, string>) =>
  json(status, { error: { code, message: '', fields } })

export const me: components['schemas']['Me'] = {
  id: 'u1', display_name: 'Minh', email: 'a@b.co', email_verified: true, locale: 'en', base_currency: 'KRW', timezone: 'Asia/Seoul', daily_reminder_enabled: false, daily_reminder_hour: 20, has_password: true, identities: [],
}

export const account = (over: Partial<components['schemas']['AccountView']> = {}): components['schemas']['AccountView'] => ({
  id: 'a1',
  name: 'Shinhan',
  kind: 'bank',
  currency: 'KRW',
  is_cash: true,
  opened_on: '2026-12-01',
  archived: false,
  balance: { amount_minor: 100000, currency: 'KRW' },
  opening_balance: { amount_minor: 30000, currency: 'KRW' },
  ...over,
})

export const person = (over: Partial<components['schemas']['Counterparty']> = {}): components['schemas']['Counterparty'] => ({
  id: 'p1', name: 'Lan', archived: false, balances: [], ...over,
})

type EntryView = components['schemas']['EntryView']

export const entry = (event: NonNullable<EntryView['event']>, over: Partial<EntryView> = {}): EntryView => ({
  id: 'e1', type: event.type, occurred_on: '2026-12-20', description: '', status: 'confirmed', postings: [], event, ...over,
})

let sent: { key: string; body: unknown; idempotencyKey: string | null }[] = []

// Most screens show entries and their names; a test that is not about them has none.
const emptyLedger: Record<string, Handler> = {
  'GET /api/v1/accounts': () => json(200, []),
  'GET /api/v1/counterparties': () => json(200, []),
  'GET /api/v1/categories': () => json(200, []),
  'GET /api/v1/entries': () => json(200, { items: [] }),
  'GET /api/v1/entries/to-confirm': () => json(200, { count: 0, amounts: [] }),
  'GET /api/v1/bills': () => json(200, []),
  'GET /api/v1/notifications': () => json(200, { unread_count: 0, items: [] }),
}

/** Answers "METHOD /path" with its handler. Without one, the ledger is empty and anything else is a 404. */
export function serve(handlers: Record<string, Handler>) {
  fetchMock.mockImplementation(async (req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    const text = await req.clone().text()
    const body: unknown = text ? JSON.parse(text) : undefined
    sent.push({ key, body, idempotencyKey: req.headers.get('Idempotency-Key') })
    return (handlers[key] ?? emptyLedger[key])?.(body, req) ?? failure(404, 'not_found')
  })
}

export const calls = () => sent.map((s) => s.key)

/** The bodies sent to "METHOD /path", in order. */
export const bodies = (key: string) => sent.filter((s) => s.key === key).map((s) => s.body)

/** The idempotency keys sent to "METHOD /path", in order. */
export const idempotencyKeys = (key: string) => sent.filter((s) => s.key === key).map((s) => s.idempotencyKey)

export function renderAt(path: string) {
  render(
    <ThemeProvider>
      <RouterProvider router={createMemoryRouter(routes, { initialEntries: [path] })} />
    </ThemeProvider>,
  )
}

export const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })
/** Taps a button of a group, such as a category. */
export const pick = (group: string, name: string) => fireEvent.click(within(screen.getByRole('group', { name: group })).getByRole('button', { name }))
/** The pressed buttons of a group. */
export const picked = (group: string) =>
  within(screen.getByRole('group', { name: group })).getAllByRole('button').filter((b) => b.getAttribute('aria-pressed') === 'true').map((b) => b.textContent)
export const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
export const describedBy = (label: string) =>
  (screen.getByLabelText(label).getAttribute('aria-describedby') ?? '').split(' ').map((id) => document.getElementById(id)?.textContent)

beforeEach(() => i18n.changeLanguage('en'))
afterEach(() => {
  cleanup()
  fetchMock.mockReset()
  sent = []
  localStorage.clear()
})
