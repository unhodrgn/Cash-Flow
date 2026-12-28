import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { focusManager } from '@tanstack/react-query'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { RouterProvider, createMemoryRouter } from 'react-router'
import { routes } from '@/app/routes'
import i18n, { changeLocale } from '@/i18n'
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

const me = { id: 'u1', display_name: 'Minh', email: 'a@b.co', email_verified: true, locale: 'ko', base_currency: 'KRW', timezone: 'Asia/Seoul', daily_reminder_enabled: false, daily_reminder_hour: 20, has_password: true, identities: [] }

/** Routes a fetch by "METHOD /path" to a response. */
function serve(handlers: Record<string, () => Response>) {
  fetchMock.mockImplementation((req: Request) => {
    const key = `${req.method} ${new URL(req.url).pathname}`
    return Promise.resolve(handlers[key]?.() ?? json(404, { error: { code: 'not_found', message: '' } }))
  })
}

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

it('redirects to login on 401', async () => {
  serve({ 'GET /api/v1/me': () => json(401, { error: { code: 'unauthenticated', message: '' } }) })
  renderAt('/')
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
})

it('login sets language from profile', async () => {
  serve({
    'GET /api/v1/me': () => json(401, { error: { code: 'unauthenticated', message: '' } }),
    'POST /api/v1/auth/login': () => json(200, me),
  })
  renderAt('/login')
  fireEvent.change(await screen.findByLabelText('Email'), { target: { value: 'a@b.co' } })
  fireEvent.change(screen.getByLabelText('Password'), { target: { value: 'correct horse battery' } })
  fireEvent.click(screen.getByRole('button', { name: 'Log in' }))
  expect(await screen.findByText('안녕하세요, Minh님')).toBeTruthy()
  expect(i18n.language).toBe('ko')
})

it('shows the password on request, and never submits by that', async () => {
  serve({ 'GET /api/v1/me': () => json(401, { error: { code: 'unauthenticated', message: '' } }) })
  renderAt('/login')
  const password = await screen.findByLabelText('Password')
  fireEvent.change(password, { target: { value: 'correct horse battery' } })
  const show = screen.getByRole('button', { name: 'Show password' })
  expect([password.getAttribute('type'), show.getAttribute('aria-pressed')]).toEqual(['password', 'false'])
  fireEvent.click(show)
  expect([password.getAttribute('type'), show.getAttribute('aria-pressed')]).toEqual(['text', 'true'])
  expect(screen.getByDisplayValue('correct horse battery')).toBe(password)
  fireEvent.click(show)
  expect(password.getAttribute('type')).toBe('password')
  expect(fetchMock.mock.calls.some(([r]: Request[]) => r.method === 'POST')).toBe(false)
})

it('signup shows field errors', async () => {
  serve({
    'GET /api/v1/me': () => json(401, { error: { code: 'unauthenticated', message: '' } }),
    'POST /api/v1/auth/signup': () =>
      json(422, { error: { code: 'validation', message: '', fields: { password: 'too_short' } } }),
  })
  renderAt('/signup')
  fireEvent.submit((await screen.findByLabelText('Password')).closest('form')!)
  const field = await screen.findByText('Too short')
  expect(screen.getByLabelText('Password').getAttribute('aria-describedby')).toContain(field.id)
})

it('signup reads invite from the link', async () => {
  serve({ 'GET /api/v1/me': () => json(401, { error: { code: 'unauthenticated', message: '' } }) })
  renderAt('/signup?invite=abc')
  const input = (await screen.findByLabelText('Invite code')) as HTMLInputElement
  await waitFor(() => expect(input.value).toBe('abc'))
})

it('login page shows oauth error', async () => {
  serve({ 'GET /api/v1/me': () => json(401, { error: { code: 'unauthenticated', message: '' } }) })
  renderAt('/login?error=oauth_failed&provider=kakao')
  expect(await screen.findByText('Signing in with Kakao failed')).toBeTruthy()
})

const unauth = () => json(401, { error: { code: 'unauthenticated', message: '' } })
/** The ledger of a new user. */
const nothing = (req: Request) => json(200, new URL(req.url).pathname === '/api/v1/entries' ? { items: [] } : [])

it('shows an error, not the login page, when /me fails with 500', async () => {
  serve({ 'GET /api/v1/me': () => json(500, { error: { code: 'internal', message: '' } }) })
  renderAt('/')
  expect(await screen.findByText('Something went wrong. Please try again.')).toBeTruthy()
  expect(screen.queryByRole('heading', { name: 'Log in' })).toBeNull()
})

it('logged-in user on /login is sent home', async () => {
  serve({ 'GET /api/v1/me': () => json(200, { ...me, locale: 'en' }) })
  renderAt('/login')
  expect(await screen.findByText('Hello, Minh')).toBeTruthy()
})

it('logout posts and shows the login page, even when the request fails', async () => {
  serve({ 'GET /api/v1/me': () => json(200, { ...me, locale: 'en' }) })
  renderAt('/settings')
  await screen.findByRole('button', { name: 'Log out' })
  fetchMock.mockImplementation((req: Request) =>
    req.method === 'POST' ? Promise.reject(new TypeError('offline')) : Promise.resolve(json(200, { ...me, locale: 'en' })),
  )
  fireEvent.click(screen.getByRole('button', { name: 'Log out' }))
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
  const posts = fetchMock.mock.calls.map(([r]: Request[]) => `${r.method} ${new URL(r.url).pathname}`)
  expect(posts).toContain('POST /api/v1/auth/logout')
})

it('logout sends POST /auth/logout', async () => {
  serve({ 'GET /api/v1/me': () => json(200, { ...me, locale: 'en' }), 'POST /api/v1/auth/logout': () => new Response(null, { status: 204 }) })
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('button', { name: 'Log out' }))
  expect(await screen.findByRole('heading', { name: 'Log in' })).toBeTruthy()
  const posts = fetchMock.mock.calls.map(([r]: Request[]) => `${r.method} ${new URL(r.url).pathname}`)
  expect(posts).toContain('POST /api/v1/auth/logout')
})

it('the header has only notifications and settings when signed in', async () => {
  let answer: (() => void) | undefined
  fetchMock.mockImplementation((req: Request) =>
    new URL(req.url).pathname === '/api/v1/me' ? new Promise<Response>((r) => (answer = () => r(json(200, { ...me, locale: 'en' })))) : Promise.resolve(nothing(req)),
  )
  renderAt('/')
  await waitFor(() => expect(answer).toBeDefined())
  const header = within(screen.getByRole('banner'))
  // Nothing of a visitor's header flashes while the user loads.
  expect(header.queryAllByRole('button')).toEqual([])
  answer!()
  await screen.findByText('Hello, Minh')
  expect(header.queryAllByRole('button')).toEqual([])
  expect(header.getAllByRole('link').map((l) => l.getAttribute('href'))).toEqual(['/', '/notifications', '/settings'])
})

it('a visitor can switch the language in the header', async () => {
  serve({ 'GET /api/v1/me': unauth })
  renderAt('/login')
  fireEvent.click(await screen.findByRole('button', { name: 'Language' }))
  fireEvent.click(await screen.findByRole('menuitemradio', { name: 'Tiếng Việt' }))
  expect(await screen.findByRole('heading', { name: 'Đăng nhập' })).toBeTruthy()
  await waitFor(() => expect(screen.queryByRole('menuitemradio')).toBeNull())
  fireEvent.click(screen.getByRole('button', { name: 'Ngôn ngữ' }))
  fireEvent.click(await screen.findByRole('menuitemradio', { name: '한국어' }))
  expect(await screen.findByRole('heading', { name: '로그인' })).toBeTruthy()
})

it('signup preselects currency from language and sends the timezone', async () => {
  await i18n.changeLanguage('ko')
  let body: Record<string, string> = {}
  fetchMock.mockImplementation(async (req: Request) => {
    if (req.method === 'POST') {
      body = await req.json()
      return json(422, { error: { code: 'validation', message: '', fields: {} } })
    }
    return unauth()
  })
  renderAt('/signup?invite=abc')
  const select = (await screen.findByLabelText('통화')) as HTMLSelectElement
  expect(select.value).toBe('KRW')
  fireEvent.submit(select.closest('form')!)
  await waitFor(() => expect(body.base_currency).toBe('KRW'))
  expect(body.timezone).toBe(Intl.DateTimeFormat().resolvedOptions().timeZone)
  expect(body.locale).toBe('ko')
})

it('signup OAuth links carry the invite', async () => {
  serve({ 'GET /api/v1/me': unauth })
  renderAt('/signup?invite=abc')
  const link = await screen.findByRole('link', { name: 'Continue with Kakao' })
  const tz = encodeURIComponent(Intl.DateTimeFormat().resolvedOptions().timeZone)
  expect(link.getAttribute('href')).toBe(`/api/v1/auth/oauth/kakao/start?mode=login&invite=abc&locale=en&tz=${tz}`)
})

it('keeps the app when a background /me refetch fails', async () => {
  let fail = false
  fetchMock.mockImplementation(async (req: Request) => {
    if (new URL(req.url).pathname === '/api/v1/me') {
      return fail ? json(500, { error: { code: 'internal', message: '' } }) : json(200, { ...me, locale: 'en' })
    }
    return nothing(req)
  })
  renderAt('/')
  await screen.findByText('Hello, Minh')
  fail = true
  const meCalls = () => fetchMock.mock.calls.filter(([r]: Request[]) => r.method === 'GET' && new URL(r.url).pathname === '/api/v1/me').length
  const before = meCalls()
  focusManager.setFocused(false)
  focusManager.setFocused(true) // window focus triggers a refetch of the stale query
  await waitFor(() => expect(meCalls()).toBeGreaterThan(before))
  await new Promise((r) => setTimeout(r, 50))
  expect(screen.queryByRole('alert')).toBeNull()
  expect(screen.getByText('Hello, Minh')).toBeTruthy()
})

it('applies the profile language when /me loads', async () => {
  serve({ 'GET /api/v1/me': () => json(200, me) })
  renderAt('/')
  expect(await screen.findByText('안녕하세요, Minh님')).toBeTruthy()
  expect(i18n.language).toBe('ko')
})

it('a language picked while /me is in flight is not undone by its reply', async () => {
  let release: (() => void) | undefined
  fetchMock.mockImplementation((req: Request) => {
    if (new URL(req.url).pathname !== '/api/v1/me') return Promise.resolve(nothing(req))
    // Held open until the test has changed the language; then answers with the old one.
    return new Promise<Response>((r) => (release = () => r(json(200, { ...me, locale: 'en' }))))
  })
  renderAt('/')
  await waitFor(() => expect(release).toBeDefined())
  await act(() => changeLocale('vi'))
  await act(async () => release!())
  expect(await screen.findByText('Xin chào, Minh')).toBeTruthy()
  expect(i18n.language).toBe('vi')
})

it('login and signup link to privacy', async () => {
  serve({ 'GET /api/v1/me': unauth })
  renderAt('/login')
  expect((await screen.findByRole('link', { name: 'Privacy notice' })).getAttribute('href')).toBe('/privacy')
  cleanup()
  renderAt('/signup')
  expect((await screen.findByRole('link', { name: 'Privacy notice' })).getAttribute('href')).toBe('/privacy')
})
