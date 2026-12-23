import { afterEach, expect, it, vi } from 'vitest'
import { addMonths, monthName, previousRange, rangeOf } from './months'

afterEach(() => vi.unstubAllEnvs())

it.each([
  ['2026-01', -1, '2025-12'],
  ['2026-12', 1, '2027-01'],
  ['2026-03', -5, '2025-10'],
])('%s and %i months is %s', (month, n, wanted) => {
  expect(addMonths(month, n)).toBe(wanted)
})

it.each([
  ['2028-02', '2028-02-29'],
  ['2026-02', '2026-02-28'],
  ['2026-12', '2026-12-31'],
])('%s ends on %s', (month, to) => {
  expect(rangeOf(month)).toEqual({ from: `${month}-01`, to })
})

it.each([
  // The running month: the same days, and never the 3rd of March.
  ['2026-03', '2026-03-31', '2026-02-01', '2026-02-28'],
  ['2026-12', '2026-12-23', '2026-11-01', '2026-11-23'],
  ['2026-01', '2026-01-05', '2025-12-01', '2025-12-05'],
  // A month that ended: the whole one before it.
  ['2026-02', '2026-03-05', '2026-01-01', '2026-01-31'],
])('%s on %s is compared with %s to %s', (month, today, from, to) => {
  expect(previousRange(month, today)).toEqual({ from, to })
})

it.each(['America/New_York', 'Pacific/Auckland'])('a month is not shifted on a phone in %s', (zone) => {
  vi.stubEnv('TZ', zone)
  expect(addMonths('2026-01', -1)).toBe('2025-12')
  expect(rangeOf('2026-01')).toEqual({ from: '2026-01-01', to: '2026-01-31' })
  expect(monthName('2026-01', 'en')).toBe('Jan 2026')
})
