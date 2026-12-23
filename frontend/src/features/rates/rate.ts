/** A rate typed by the user as a plain decimal string, or null when it is unclear or invalid. */
export function parseRate(text: string): string | null {
  // NFKC turns full-width digits and separators into plain ones.
  const typed = text.normalize('NFKC').replace(/\s/g, '')
  if (/^\d+$/.test(typed)) return typed

  const single = /^(\d+)[.,](\d+)$/.exec(typed)
  if (single) {
    const [, whole, frac] = single
    // e.g. "1.337" or "1,337" could be either a thousands separator or three decimals.
    if (frac.length === 3 && /^[1-9]\d{0,2}$/.test(whole)) return null
    return `${whole}.${frac}`
  }

  const grouped = /^([1-9]\d{0,2}(?:([.,])\d{3})+)([.,])(\d+)$/.exec(typed)
  if (grouped) {
    const [, whole, groupSep, decSep, frac] = grouped
    if (groupSep === decSep) return null
    return `${whole.replace(/[.,]/g, '')}.${frac}`
  }

  return null
}

/** Formats a decimal rate string for reading without turning it into a float. */
export function formatRate(rate: string, locale: string): string {
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 10 }).format(rate as Intl.StringNumericLiteral)
}
