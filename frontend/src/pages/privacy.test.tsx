import { act, cleanup, render, screen } from '@testing-library/react'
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

it('renders publicly when signed out', async () => {
  fetchMock.mockImplementation(() => Promise.resolve(json(401, { error: { code: 'unauthenticated', message: '' } })))
  renderAt('/privacy')
  expect(await screen.findByRole('heading', { name: 'Privacy notice' })).toBeTruthy()
  expect(screen.getByText(/no end-to-end encryption/i)).toBeTruthy()
  expect(screen.getByText(/does not read/i)).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Back to log in' }).getAttribute('href')).toBe('/login')
  expect(screen.queryByRole('heading', { name: 'Log in' })).toBeNull()
})

it('renders when signed in with link back to settings', async () => {
  fetchMock.mockImplementation(() => Promise.resolve(json(200, me)))
  renderAt('/privacy')
  expect(await screen.findByRole('heading', { name: 'Privacy notice' })).toBeTruthy()
  expect((await screen.findByRole('link', { name: 'Back to settings' })).getAttribute('href')).toBe('/settings')
})

it('renders in all four languages', async () => {
  fetchMock.mockImplementation(() => Promise.resolve(json(401, { error: { code: 'unauthenticated', message: '' } })))
  renderAt('/privacy')
  expect(await screen.findByRole('heading', { name: 'Privacy notice' })).toBeTruthy()

  await act(() => i18n.changeLanguage('vi'))
  expect(screen.getByRole('heading', { name: 'Thông báo quyền riêng tư' })).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Quay lại đăng nhập' })).toBeTruthy()

  await act(() => i18n.changeLanguage('ko'))
  expect(screen.getByRole('heading', { name: '개인정보 안내' })).toBeTruthy()
  expect(screen.getByRole('link', { name: '로그인으로 돌아가기' })).toBeTruthy()

  await act(() => i18n.changeLanguage('zh'))
  expect(screen.getByRole('heading', { name: '隐私说明' })).toBeTruthy()
  expect(screen.getByRole('link', { name: '返回登录' })).toBeTruthy()
})

it('renders even if /me fails with 500', async () => {
  fetchMock.mockImplementation(() => Promise.resolve(json(500, { error: { code: 'internal', message: '' } })))
  renderAt('/privacy')
  expect(await screen.findByRole('heading', { name: 'Privacy notice' })).toBeTruthy()
  expect(screen.getByText(/no end-to-end encryption/i)).toBeTruthy()
  expect(screen.getByRole('link', { name: 'Back to log in' }).getAttribute('href')).toBe('/login')
})
