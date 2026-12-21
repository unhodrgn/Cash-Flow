import { act, cleanup, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { ThemeProvider, useTheme } from './ThemeProvider'

function mockPrefersDark(dark: boolean) {
  window.matchMedia = vi.fn().mockReturnValue({
    matches: dark,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  })
}

beforeEach(() => mockPrefersDark(false))

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  localStorage.clear()
  document.documentElement.classList.remove('dark')
})

const renderTheme = () => renderHook(() => useTheme(), { wrapper: ThemeProvider })

it('dark adds class and persists', () => {
  const { result } = renderTheme()
  act(() => result.current.setTheme('dark'))
  expect(document.documentElement.classList.contains('dark')).toBe(true)
  expect(localStorage.getItem('cashflow.theme')).toBe('dark')
})

it('system follows prefers-color-scheme', () => {
  mockPrefersDark(true)
  const dark = renderTheme()
  act(() => dark.result.current.setTheme('system'))
  expect(document.documentElement.classList.contains('dark')).toBe(true)
  dark.unmount()

  mockPrefersDark(false)
  const light = renderTheme()
  act(() => light.result.current.setTheme('system'))
  expect(document.documentElement.classList.contains('dark')).toBe(false)
})

it('works when localStorage throws', () => {
  const boom = () => {
    throw new Error('storage blocked')
  }
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(boom)
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(boom)
  const { result } = renderTheme()
  act(() => result.current.setTheme('dark'))
  expect(document.documentElement.classList.contains('dark')).toBe(true)
})
