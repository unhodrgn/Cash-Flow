import i18n from '@/i18n'

type ErrorDetail = { code?: string; fields?: Record<string, string> }
const detail = (body: unknown) => (body as { error?: ErrorDetail } | null)?.error

/** i18n key for an API error body; falls back to `errors.unknown` for codes without a translation. */
export function errorKey(body: unknown): string {
  const key = `errors.${detail(body)?.code}`
  return i18n.exists(key) ? key : 'errors.unknown'
}

/** Field name → snake_case reason from a `validation` error body. */
export const errorFields = (body: unknown) => detail(body)?.fields ?? {}
