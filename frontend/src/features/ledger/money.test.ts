import { expect, it } from 'vitest'
import { currencies } from '@/i18n/options'
import { amountText, formatMoney, parseAmount } from './money'

it.each([
  ['KRW', '9500', 9500],
  ['KRW', '9,500', 9500],
  ['KRW', '9.500', 9500],
  ['KRW', '９５００', 9500],
  ['KRW', '９，５００', 9500],
  ['KRW', ' 9 500 ', 9500],
  ['KRW', '1,234,567', 1234567],
  ['KRW', '-5000', -5000],
  ['KRW', '-5,000', -5000],
  ['KRW', '0', 0],
  ['KRW', '-0', 0],
  ['KRW', '1000000000000000', 10 ** 15],
  ['KRW', '12.5', null],
  ['KRW', '9,50', null],
  ['KRW', '0.500', null],
  ['KRW', '1,234.567', null],
  ['KRW', '1234,567', null],
  ['KRW', '1000000000000001', null],
  ['KRW', '-1000000000000001', null],
  ['KRW', '', null],
  ['KRW', '-', null],
  ['KRW', 'abc', null],
  ['KRW', '1e3', null],
  ['VND', '50.000', 50000],
  ['USD', '12.5', 1250],
  ['USD', '12,50', 1250],
  ['USD', '1.234,56', 123456],
  ['USD', '1,234.56', 123456],
  ['USD', '1,234', 123400],
  ['USD', '0.05', 5],
  ['USD', '-0.05', -5],
  ['USD', '12.345,6', 1234560],
  ['USD', '10000000000000', 10 ** 15],
  ['USD', '10000000000000.01', null],
  ['USD', '1.2.3', null],
  ['USD', '1,234,56', null],
  ['USD', '12.', null],
  ['USD', '.5', null],
  ['USD', '0.500', null],
  ['CNY', '1.234,56', 123456],
])('parses amounts: %s "%s" is %s', (currency, text, minor) => {
  expect(parseAmount(text, currency)).toBe(minor) // toBe tells 0 from -0
})

it.each(currencies)('an amount in %s survives the input', (currency) => {
  for (const minor of [0, 5, 1250, 10 ** 15, -5, -1250]) {
    expect(parseAmount(amountText(minor, currency), currency)).toBe(minor)
  }
})

it('writes an amount for an input', () => {
  expect(amountText(1250, 'USD')).toBe('12.50')
  expect(amountText(1250, 'KRW')).toBe('1250')
})

it('formats money in its own decimals', () => {
  expect(formatMoney({ amount_minor: 1250, currency: 'USD' }, 'en')).toBe('$12.50')
  expect(formatMoney({ amount_minor: 1250, currency: 'KRW' }, 'en')).toBe('₩1,250')
  expect(formatMoney({ amount_minor: -5, currency: 'CNY' }, 'zh')).toBe('-¥0.05')
  expect(formatMoney({ amount_minor: 999999999999999, currency: 'USD' }, 'en')).toBe('$9,999,999,999,999.99')
})
