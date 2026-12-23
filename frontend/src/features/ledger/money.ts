import { minorUnits } from '@/i18n/options'
import type { components } from '@/lib/api/schema'

export type Money = components['schemas']['Money']

const MAX_MINOR = 10n ** 15n

/** What the user typed, in minor units; null if it is not clearly one amount. */
export function parseAmount(text: string, currency: string): number | null {
  // NFKC turns full-width digits and signs into plain ones.
  const typed = text.normalize('NFKC').replace(/\s/g, '')
  const match = /^(-?)(\d+|[1-9]\d{0,2}(?:([.,])\d{3})(?:\3\d{3})*)(?:([.,])(\d{1,2}))?$/.exec(typed)
  if (!match) return null
  const [, sign, whole, grouping, point, decimals = ''] = match
  const units = minorUnits[currency]
  if (point && (units === 0 || point === grouping)) return null
  const minor = BigInt(whole.replace(/[.,]/g, '') + decimals.padEnd(units, '0'))
  if (minor > MAX_MINOR) return null
  return Number(sign ? -minor : minor)
}

/** The amount as text for an input, e.g. 1250 USD → "12.50". */
export function amountText(minor: number, currency: string): string {
  const units = minorUnits[currency]
  const digits = String(Math.abs(minor)).padStart(units + 1, '0')
  const text = units ? `${digits.slice(0, -units)}.${digits.slice(-units)}` : digits
  return minor < 0 ? `-${text}` : text
}

/** The amount for reading; `signed` also writes the sign of one above 0. */
export function formatMoney({ amount_minor, currency }: Money, locale: string, signed = false): string {
  // A decimal string, so the amount never becomes a float.
  const amount = amountText(amount_minor, currency) as Intl.StringNumericLiteral
  return new Intl.NumberFormat(locale, { style: 'currency', currency, signDisplay: signed ? 'exceptZero' : 'auto' }).format(amount)
}
