import { account, json, me, renderAt, serve } from '@/test/app'
import { fireEvent, screen, waitFor } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import i18n from '@/i18n'
import { routes } from './routes'

vi.mock('@/test/pages', () => ({})) // here the pages must load on demand
const loaded = vi.hoisted(() => vi.fn())
vi.mock('@/pages/PrivacyPage', (original) => {
  loaded()
  return original()
})
const slow = vi.hoisted(() => {
  let resolve = () => {}
  return { promise: new Promise<void>((r) => (resolve = r)), resolve: () => resolve() }
})
vi.mock('@/pages/SettingsPage', async (original) => {
  await slow.promise
  return original()
})
vi.mock('@/pages/RatesPage', () => {
  throw new Error('chunk is gone')
})

const signedIn = { 'GET /api/v1/me': () => json(200, me) }

it('loads a page that is opened less often only when it is visited', async () => {
  serve(signedIn)
  renderAt('/')
  expect(await screen.findByRole('navigation')).toBeTruthy()
  expect(loaded).not.toHaveBeenCalled()

  renderAt('/privacy')
  expect(await screen.findByRole('heading', { name: 'Privacy notice' })).toBeTruthy()
  expect(loaded).toHaveBeenCalledTimes(1)
})

it('shows an error inside the app when a page cannot be loaded', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {})
  serve(signedIn)
  renderAt('/rates')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  expect(screen.getByRole('navigation')).toBeTruthy()
})

it('shows progress while the code of the next page loads, and keeps the old page', async () => {
  serve(signedIn)
  renderAt('/')
  const link = await screen.findByRole('link', { name: 'Settings' })
  await screen.findByText('Hello, Minh')
  expect(screen.queryByRole('progressbar')).toBeNull()

  fireEvent.click(link)
  expect(await screen.findByRole('progressbar', { name: 'Loading' })).toBeTruthy()
  expect(screen.getByText('Hello, Minh')).toBeTruthy()

  slow.resolve()
  expect(await screen.findByRole('heading', { name: 'Settings' })).toBeTruthy()
  await waitFor(() => expect(screen.queryByRole('progressbar')).toBeNull())
})

it('names the page in the title of the window, without names from the ledger', async () => {
  serve({ ...signedIn, 'GET /api/v1/accounts': () => json(200, [account()]) })
  renderAt('/')
  await waitFor(() => expect(document.title).toBe('Home · Cash Flow'))
  fireEvent.click(await screen.findByRole('link', { name: 'Accounts' }))
  await waitFor(() => expect(document.title).toBe('Accounts · Cash Flow'))
  fireEvent.click(await screen.findByRole('link', { name: /Shinhan/ }))
  expect(await screen.findByRole('heading', { name: 'Shinhan' })).toBeTruthy()
  expect(document.title).toBe('Accounts · Cash Flow')
})

it('gives every page a title', () => {
  for (const { handle } of routes[0].children) expect(i18n.exists(handle), handle).toBe(true)
})

it('skips the menu to the content, and keeps the address', async () => {
  serve(signedIn)
  renderAt('/entries')
  await screen.findByRole('navigation')
  fireEvent.click(screen.getByRole('link', { name: 'Skip to content' }))
  expect(document.activeElement).toBe(screen.getByRole('main'))
  expect(location.hash).toBe('')
})
