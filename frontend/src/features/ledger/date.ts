/** Today in the time zone, as `YYYY-MM-DD`. */
export function todayIn(timeZone: string, now = new Date()): string {
  const format = new Intl.DateTimeFormat('en-US', { timeZone, year: 'numeric', month: '2-digit', day: '2-digit' })
  const parts = Object.fromEntries(format.formatToParts(now).map((p) => [p.type, p.value]))
  return `${parts.year}-${parts.month}-${parts.day}`
}

/** Whether the text is a `YYYY-MM-DD` date that exists; browsers read the 30th of February as a day in March. */
export function isDate(text: string): boolean {
  const date = new Date(text)
  return !isNaN(date.getTime()) && date.toISOString().slice(0, 10) === text
}

/** A `YYYY-MM-DD` date for reading. */
export function formatDate(iso: string, locale: string): string {
  // The date is read as midnight UTC, so it is written in UTC too.
  return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone: 'UTC' }).format(new Date(iso))
}

/** From one date to another, both written out. */
export const formatRange = (from: string, to: string, locale: string) => `${formatDate(from, locale)} – ${formatDate(to, locale)}`
