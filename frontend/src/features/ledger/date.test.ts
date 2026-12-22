import { afterEach, expect, it, vi } from 'vitest'
import { formatDate, todayIn } from './date'

afterEach(() => vi.unstubAllEnvs())

it.each([
  ['Asia/Seoul', '2026-12-23'],
  ['Asia/Ho_Chi_Minh', '2026-12-22'],
  ['America/New_York', '2026-12-22'],
])('today uses the profile time zone: %s', (zone, day) => {
  expect(todayIn(zone, new Date('2026-12-22T15:30:00Z'))).toBe(day)
})

it('today pads the month and the day', () => {
  expect(todayIn('UTC', new Date('2027-01-05T00:00:00Z'))).toBe('2027-01-05')
})

it.each(['America/New_York', 'Pacific/Auckland'])('a date is not shifted on a phone in %s', (zone) => {
  vi.stubEnv('TZ', zone)
  expect(formatDate('2026-12-01', 'en')).toBe('Dec 1, 2026')
})
