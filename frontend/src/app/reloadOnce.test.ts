import { afterEach, expect, it, vi } from 'vitest'
import { reloadOnce } from './reloadOnce'

afterEach(() => {
  vi.restoreAllMocks()
  sessionStorage.clear()
})

it('reloads only once for the same build', () => {
  const reload = vi.fn()
  reloadOnce(reload)
  reloadOnce(reload)
  expect(reload).toHaveBeenCalledTimes(1)
})

it('reloads again when the last reload was from an older build', () => {
  sessionStorage.setItem('cashflow.reloadedFrom', 'https://app.example/assets/index-old.js')
  const reload = vi.fn()
  reloadOnce(reload)
  expect(reload).toHaveBeenCalledTimes(1)
})

it('does not reload when offline, or when it cannot remember that it did', () => {
  const reload = vi.fn()
  vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false)
  reloadOnce(reload)
  vi.restoreAllMocks()
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new Error('blocked')
  })
  reloadOnce(reload)
  expect(reload).not.toHaveBeenCalled()
})
