import { expect, it } from 'vitest'
import { formatRate, parseRate } from './rate'

it.each([
  ['190', '190'],
  ['190,5', '190.5'],
  ['6.7124', '6.7124'],
  ['26,071.88', '26071.88'],
  ['26.071,88', '26071.88'],
  ['1.337', null],
  ['1,337', null],
  ['0.747', '0.747'],
  ['0,747', '0.747'],
  ['１９０．５', '190.5'],
  ['1e3', null],
  ['-5', null],
  ['', null],
  ['1.2.3', null],
  ['12.', null],
  ['.5', null],
  ['1,234,56', null],
])('parseRate("%s") is %s', (input, expected) => {
  expect(parseRate(input)).toBe(expected)
})

it('formatRate preserves decimals without float truncation', () => {
  expect(formatRate('1337.544435', 'en')).toBe('1,337.544435')
  expect(formatRate('199.26', 'en')).toBe('199.26')
  expect(formatRate('199.26', 'vi')).toBe('199,26')
})
