// Months are `YYYY-MM` strings, read as UTC so that no time zone shifts them.
const firstDay = (month: string) => new Date(`${month}-01T00:00:00Z`)

export function addMonths(month: string, n: number): string {
  const date = firstDay(month)
  date.setUTCMonth(date.getUTCMonth() + n)
  return date.toISOString().slice(0, 7)
}

/** The first and the last day of the month. */
export function rangeOf(month: string): { from: string; to: string } {
  const last = firstDay(addMonths(month, 1))
  last.setUTCDate(0)
  return { from: `${month}-01`, to: last.toISOString().slice(0, 10) }
}

/** What a month is compared with: the whole month before, or its same days while the month is running. */
export function previousRange(month: string, today: string): { from: string; to: string } {
  const { from, to } = rangeOf(addMonths(month, -1))
  const sameDay = from.slice(0, 8) + today.slice(8)
  return { from, to: month === today.slice(0, 7) && sameDay < to ? sameDay : to }
}

export const monthName = (month: string, locale: string) =>
  new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', timeZone: 'UTC' }).format(firstDay(month))
