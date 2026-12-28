import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { RouterProvider, createMemoryRouter } from 'react-router'
import { routes } from '@/app/routes'
import i18n from '@/i18n'
import '@/test/pages'
import { ThemeProvider } from '@/theme/ThemeProvider'

// openapi-fetch captures globalThis.fetch when the client module loads, so mock it before imports.
const fetchMock = vi.hoisted(() => {
  const mock = vi.fn()
  globalThis.fetch = mock
  return mock
})

const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })

const me = { id: 'u1', display_name: 'Minh', email: 'a@b.co', email_verified: true, locale: 'en', base_currency: 'KRW', timezone: 'Asia/Seoul', daily_reminder_enabled: false, daily_reminder_hour: 20, has_password: true, identities: [] as string[] }

function serve(handlers: Record<string, () => Response | Promise<Response>>) {
  fetchMock.mockImplementation((req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    return Promise.resolve(handlers[key]?.() ?? json(404, { error: { code: 'not_found', message: '' } }))
  })
}

const calls = () => fetchMock.mock.calls.map(([r]: Request[]) => `${r.method} ${new URL(r.url).pathname}`)

function renderAt(path: string) {
  render(
    <ThemeProvider>
      <RouterProvider router={createMemoryRouter(routes, { initialEntries: [path] })} />
    </ThemeProvider>,
  )
}

beforeEach(() => i18n.changeLanguage('en'))
afterEach(() => {
  cleanup()
  fetchMock.mockReset()
  localStorage.clear()
})

it('saves settings with one patch', async () => {
  const bodies: unknown[] = []
  fetchMock.mockImplementation(async (req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    if (key === 'PATCH /api/v1/me') {
      const body = await req.json()
      bodies.push(body)
      return json(200, { ...me, ...body })
    }
    if (key === 'GET /api/v1/me') return json(200, me)
    return json(404, { error: { code: 'not_found', message: '' } })
  })
  renderAt('/settings')
  fireEvent.change(await screen.findByLabelText('Base currency'), { target: { value: 'VND' } })
  fireEvent.click(screen.getByRole('button', { name: 'Save' }))
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(bodies).toEqual([{
    display_name: 'Minh',
    locale: 'en',
    base_currency: 'VND',
    timezone: 'Asia/Seoul',
    daily_reminder_enabled: false,
    daily_reminder_hour: 20,
  }])
})

it('saves daily reminder toggle and hour', async () => {
  const bodies: unknown[] = []
  fetchMock.mockImplementation(async (req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    if (key === 'PATCH /api/v1/me') {
      const body = await req.json()
      bodies.push(body)
      return json(200, { ...me, ...body })
    }
    if (key === 'GET /api/v1/me') return json(200, me)
    return json(404, { error: { code: 'not_found', message: '' } })
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByLabelText('Daily spending reminder'))
  fireEvent.change(screen.getByLabelText('Reminder time'), { target: { value: '21' } })
  fireEvent.click(screen.getByRole('button', { name: 'Save' }))
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(bodies).toEqual([{
    display_name: 'Minh',
    locale: 'en',
    base_currency: 'KRW',
    timezone: 'Asia/Seoul',
    daily_reminder_enabled: true,
    daily_reminder_hour: 21,
  }])
})

it('shows field errors from a 422', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'PATCH /api/v1/me': () => json(422, { error: { code: 'validation', message: '', fields: { display_name: 'too_long' } } }),
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Save' }))
  expect(await screen.findByText('Too long')).toBeTruthy()
  expect(screen.getByRole('alert').textContent).toBe('Please check the highlighted fields')
})

it('shows linked state', async () => {
  serve({ 'GET /api/v1/me': () => json(200, { ...me, identities: ['google'] }) })
  renderAt('/settings')
  expect(await screen.findByText('Linked')).toBeTruthy()
  const link = screen.getByRole('link', { name: 'Link' })
  const tz = encodeURIComponent(Intl.DateTimeFormat().resolvedOptions().timeZone)
  expect(link.getAttribute('href')).toBe(`/api/v1/auth/oauth/kakao/start?mode=link&locale=en&tz=${tz}`)
})

it('welcome after oauth signup', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings?welcome=1')
  expect(await screen.findByText('Welcome! Please check your language, currency and time zone.')).toBeTruthy()
})

it('shows oauth link results', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings?error=identity_in_use&provider=kakao')
  expect(await screen.findByText('This Kakao account is linked to another user')).toBeTruthy()
})

it('shows linked-now message', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings?linked=google')
  expect(await screen.findByText('Google is now linked')).toBeTruthy()
})

it('logout all goes to login', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'POST /api/v1/auth/logout-all': () => new Response(null, { status: 204 }),
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Log out on all devices' }))
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
  await waitFor(() => expect(calls()).toContain('POST /api/v1/auth/logout-all'))
})

function patchServer(bodies: unknown[], meOverride = me) {
  fetchMock.mockImplementation(async (req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    if (key === 'PATCH /api/v1/me') {
      const body = await req.json()
      bodies.push(body)
      return json(200, { ...meOverride, ...body })
    }
    if (key === 'GET /api/v1/me') return json(200, meOverride)
    return json(404, { error: { code: 'not_found', message: '' } })
  })
}

it('changing language applies and saves immediately', async () => {
  const bodies: unknown[] = []
  patchServer(bodies)
  renderAt('/settings')
  fireEvent.change(await screen.findByRole('combobox', { name: 'Language' }), { target: { value: 'ko' } })
  expect(await screen.findByRole('button', { name: '저장' })).toBeTruthy()
  expect(bodies).toEqual([{ locale: 'ko' }])
})

it('reverts language and shows an error when saving fails', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'PATCH /api/v1/me': () => json(500, { error: { code: 'internal', message: '' } }),
  })
  renderAt('/settings')
  fireEvent.change(await screen.findByRole('combobox', { name: 'Language' }), { target: { value: 'ko' } })
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(i18n.language).toBe('en')
  expect(screen.getByRole('button', { name: 'Save' })).toBeTruthy()
})

it('save clears the notice from the url', async () => {
  patchServer([])
  renderAt('/settings?welcome=1')
  await screen.findByText(/^Welcome!/)
  fireEvent.click(screen.getByRole('button', { name: 'Save' }))
  await screen.findByText('Saved')
  await waitFor(() => expect(screen.queryByText(/^Welcome!/)).toBeNull())
})

it('lists a time zone this engine does not know', async () => {
  patchServer([], { ...me, timezone: 'Etc/Unknown' })
  renderAt('/settings')
  expect(((await screen.findByLabelText('Time zone')) as HTMLSelectElement).value).toBe('Etc/Unknown')
})

it('unknown oauth error code shows the generic message', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings?error=weird&provider=google')
  expect(await screen.findByText('Something went wrong. Please try again.')).toBeTruthy()
})

it('a session that ended sends save to the login page with a message', async () => {
  let alive = true
  const unauth = () => json(401, { error: { code: 'unauthenticated', message: '' } })
  serve({
    'GET /api/v1/me': () => (alive ? json(200, me) : unauth()),
    'PATCH /api/v1/me': () => {
      alive = false
      return unauth()
    },
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Save' }))
  expect(await screen.findByText('Your session has ended. Please log in again.')).toBeTruthy()
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
})

it('settings links to privacy and bills', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings')
  expect((await screen.findByRole('link', { name: 'Privacy notice' })).getAttribute('href')).toBe('/privacy')
  expect(screen.getByRole('link', { name: 'Recurring bills' })).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Recurring bills' }).getAttribute('href')).toBe('/bills')
})

it('password user deletes account and clears cache', async () => {
  const bodies: unknown[] = []
  let deleted = false
  fetchMock.mockImplementation(async (req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    if (key === 'GET /api/v1/me') {
      return deleted ? json(401, { error: { code: 'unauthenticated', message: '' } }) : json(200, me)
    }
    if (key === 'DELETE /api/v1/me') {
      deleted = true
      bodies.push(await req.json())
      return new Response(null, { status: 204 })
    }
    return json(404, { error: { code: 'not_found', message: '' } })
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Delete account' }))
  fireEvent.change(screen.getByLabelText('Password'), { target: { value: 'correct horse battery' } })
  fireEvent.click(screen.getByRole('button', { name: 'Delete my account permanently' }))
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
  expect(bodies).toEqual([{ password: 'correct horse battery' }])
})

it('wrong password shows error and stays on settings', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'DELETE /api/v1/me': () => json(403, { error: { code: 'wrong_password', message: '' } }),
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Delete account' }))
  fireEvent.change(screen.getByLabelText('Password'), { target: { value: 'wrong' } })
  fireEvent.click(screen.getByRole('button', { name: 'Delete my account permanently' }))
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(screen.getByText('Incorrect password')).toBeTruthy()
  expect(screen.getByRole('heading', { name: 'Settings' })).toBeTruthy()
})

it('oauth user must type DELETE to delete account', async () => {
  const bodies: unknown[] = []
  let deleted = false
  fetchMock.mockImplementation(async (req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    if (key === 'GET /api/v1/me') {
      return deleted
        ? json(401, { error: { code: 'unauthenticated', message: '' } })
        : json(200, { ...me, has_password: false, identities: ['google'] })
    }
    if (key === 'DELETE /api/v1/me') {
      deleted = true
      bodies.push(await req.json())
      return new Response(null, { status: 204 })
    }
    return json(404, { error: { code: 'not_found', message: '' } })
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Delete account' }))
  const confirmBtn = screen.getByRole('button', { name: 'Delete my account permanently' }) as HTMLButtonElement
  expect(confirmBtn.disabled).toBe(true)
  fireEvent.change(screen.getByLabelText('Type DELETE to confirm'), { target: { value: 'delete' } })
  expect(confirmBtn.disabled).toBe(true)
  fireEvent.change(screen.getByLabelText('Type DELETE to confirm'), { target: { value: 'DELETE' } })
  expect(confirmBtn.disabled).toBe(false)
  fireEvent.click(confirmBtn)
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
  expect(bodies).toEqual([{ confirm: 'DELETE' }])
})

it('cancel closes delete confirmation', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Delete account' }))
  expect(screen.getByRole('button', { name: 'Delete my account permanently' })).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  expect(screen.queryByRole('button', { name: 'Delete my account permanently' })).toBeNull()
})

it('exports json backup and triggers download', async () => {
  const createUrl = vi.fn<(blob: Blob) => string>(() => 'blob:test-json')
  const revokeUrl = vi.fn()
  const prevCreate = URL.createObjectURL
  const prevRevoke = URL.revokeObjectURL
  Object.defineProperty(URL, 'createObjectURL', { configurable: true, writable: true, value: createUrl })
  Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, writable: true, value: revokeUrl })
  const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  const origSetTimeout = window.setTimeout
  let revokeTimer: (() => void) | undefined
  const timeoutSpy = vi.spyOn(window, 'setTimeout').mockImplementation(((fn: TimerHandler, ms?: number, ...args: unknown[]) => {
    if (ms === 1000 && typeof fn === 'function') {
      revokeTimer = fn as () => void
      return 0 as unknown as ReturnType<typeof window.setTimeout>
    }
    return origSetTimeout(fn, ms, ...args)
  }) as typeof window.setTimeout)
  try {
    serve({
      'GET /api/v1/me': () => json(200, me),
      'GET /api/v1/export/json': () =>
        new Response('{"version":1}', {
          status: 200,
          headers: {
            'content-type': 'application/json',
            'content-disposition': 'attachment; filename="cashflow-export-2026-12-24.json"',
          },
        }),
    })
    renderAt('/settings')
    fireEvent.click(await screen.findByRole('button', { name: 'Export JSON backup' }))
    await waitFor(() => expect(clickSpy).toHaveBeenCalledTimes(1))
    expect(calls()).toContain('GET /api/v1/export/json')
    expect(createUrl).toHaveBeenCalledTimes(1)
    expect(createUrl.mock.calls[0]?.[0]).toBeInstanceOf(Blob)
    expect(revokeUrl).not.toHaveBeenCalled()
    expect(revokeTimer).toBeDefined()
    revokeTimer!()
    expect(revokeUrl).toHaveBeenCalledWith('blob:test-json')
  } finally {
    Object.defineProperty(URL, 'createObjectURL', { configurable: true, writable: true, value: prevCreate })
    Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, writable: true, value: prevRevoke })
    clickSpy.mockRestore()
    timeoutSpy.mockRestore()
  }
})

it('exports csv spreadsheet and triggers download', async () => {
  const createUrl = vi.fn<(blob: Blob) => string>(() => 'blob:test-csv')
  const revokeUrl = vi.fn()
  const prevCreate = URL.createObjectURL
  const prevRevoke = URL.revokeObjectURL
  Object.defineProperty(URL, 'createObjectURL', { configurable: true, writable: true, value: createUrl })
  Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, writable: true, value: revokeUrl })
  const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  const origSetTimeout = window.setTimeout
  let revokeTimer: (() => void) | undefined
  const timeoutSpy = vi.spyOn(window, 'setTimeout').mockImplementation(((fn: TimerHandler, ms?: number, ...args: unknown[]) => {
    if (ms === 1000 && typeof fn === 'function') {
      revokeTimer = fn as () => void
      return 0 as unknown as ReturnType<typeof window.setTimeout>
    }
    return origSetTimeout(fn, ms, ...args)
  }) as typeof window.setTimeout)
  try {
    serve({
      'GET /api/v1/me': () => json(200, me),
      'GET /api/v1/export/csv': () =>
        new Response('\uFEFFdate,entry_id\r\n', {
          status: 200,
          headers: {
            'content-type': 'text/csv; charset=utf-8',
            'content-disposition': 'attachment; filename="cashflow-entries-2026-12-24.csv"',
          },
        }),
    })
    renderAt('/settings')
    fireEvent.click(await screen.findByRole('button', { name: 'Export CSV spreadsheet' }))
    await waitFor(() => expect(clickSpy).toHaveBeenCalledTimes(1))
    expect(calls()).toContain('GET /api/v1/export/csv')
    expect(createUrl).toHaveBeenCalledTimes(1)
    expect(createUrl.mock.calls[0]?.[0]).toBeInstanceOf(Blob)
    expect(revokeUrl).not.toHaveBeenCalled()
    expect(revokeTimer).toBeDefined()
    revokeTimer!()
    expect(revokeUrl).toHaveBeenCalledWith('blob:test-csv')
  } finally {
    Object.defineProperty(URL, 'createObjectURL', { configurable: true, writable: true, value: prevCreate })
    Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, writable: true, value: prevRevoke })
    clickSpy.mockRestore()
    timeoutSpy.mockRestore()
  }
})

it('export failure shows error message', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/export/json': () => json(500, { error: { code: 'internal', message: '' } }),
  })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Export JSON backup' }))
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(screen.getByText('Something went wrong. Please try again.')).toBeTruthy()
})

it('imports json backup and shows imported and skipped counts', async () => {
  const bodies: unknown[] = []
  fetchMock.mockImplementation(async (req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    if (key === 'GET /api/v1/me') return json(200, me)
    if (key === 'POST /api/v1/import') {
      bodies.push(await req.json())
      return json(200, {
        categories: { imported: 1, skipped: 0 },
        counterparties: { imported: 1, skipped: 0 },
        accounts: { imported: 2, skipped: 1 },
        entries: { imported: 3, skipped: 2 },
        fx_overrides: { imported: 0, skipped: 0 },
        budgets: { imported: 0, skipped: 0 },
        recurring_bills: { imported: 0, skipped: 0 },
        planned_cash_items: { imported: 1, skipped: 1 },
      })
    }
    return json(404, { error: { code: 'not_found', message: '' } })
  })
  renderAt('/settings')
  const file = new File([JSON.stringify({ version: 1 })], 'backup.json', { type: 'application/json' })
  fireEvent.change(await screen.findByLabelText('Import JSON backup'), { target: { files: [file] } })
  fireEvent.click(screen.getByRole('button', { name: 'Import' }))
  expect(await screen.findByText('Import complete: 8 imported, 4 skipped.')).toBeTruthy()
  expect(bodies).toEqual([{ version: 1 }])
})

it('invalid json file shows error without calling api', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings')
  const file = new File(['{not json'], 'broken.json', { type: 'application/json' })
  fireEvent.change(await screen.findByLabelText('Import JSON backup'), { target: { files: [file] } })
  fireEvent.click(screen.getByRole('button', { name: 'Import' }))
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(screen.getByText("This file isn't a valid JSON backup.")).toBeTruthy()
  expect(calls()).not.toContain('POST /api/v1/import')
})

it('import conflict shows error message', async () => {
  serve({
    'GET /api/v1/me': () => json(200, me),
    'POST /api/v1/import': () => json(409, { error: { code: 'import_conflict', message: '' } }),
  })
  renderAt('/settings')
  const file = new File([JSON.stringify({ version: 1 })], 'backup.json', { type: 'application/json' })
  fireEvent.change(await screen.findByLabelText('Import JSON backup'), { target: { files: [file] } })
  fireEvent.click(screen.getByRole('button', { name: 'Import' }))
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(screen.getByText('Some records in this file conflict with existing data.')).toBeTruthy()
})

it('bills, categories and rates come first, and the theme can be changed', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/settings')
  const theme = await screen.findByLabelText('Appearance')
  const links = ['Recurring bills', 'Categories', 'Exchange rates'].map((name) => screen.getByRole('link', { name }))
  expect(links.map((l) => l.getAttribute('href'))).toEqual(['/bills', '/categories', '/rates'])
  expect(links[2].compareDocumentPosition(screen.getByLabelText('Display name'))).toBe(Node.DOCUMENT_POSITION_FOLLOWING)
  fireEvent.change(theme, { target: { value: 'dark' } })
  expect(document.documentElement.classList.contains('dark')).toBe(true)
  fireEvent.change(theme, { target: { value: 'light' } })
  expect(document.documentElement.classList.contains('dark')).toBe(false)
})
