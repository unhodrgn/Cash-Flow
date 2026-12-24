import { useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useNavigate } from 'react-router'
import { changeLocale, type Locale } from '@/i18n'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'

type Result = { data?: components['schemas']['Me']; error?: unknown }

/** Runs a login/sign-up call; on success caches `Me`, applies its language and redirects. */
export function useAuthSubmit(call: () => Promise<Result>, redirectTo = '/') {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [error, setError] = useState<string>()
  const [fields, setFields] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState(false)

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setBusy(true)
    setError(undefined)
    setFields({})
    try {
      const { data, error } = await call()
      if (data) {
        queryClient.setQueryData(['me'], data)
        await changeLocale(data.locale as Locale)
        void navigate(redirectTo, { replace: true })
      } else {
        setError(errorKey(error))
        setFields(errorFields(error))
      }
    } catch {
      setError('errors.unknown')
    } finally {
      setBusy(false)
    }
  }
  return { submit, error, fields, busy }
}
