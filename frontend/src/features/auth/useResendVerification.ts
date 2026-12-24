import { useState } from 'react'
import { api } from '@/lib/api/client'
import { errorKey } from '@/lib/api/errors'

export function useResendVerification() {
  const [busy, setBusy] = useState(false)
  const [sent, setSent] = useState(false)
  const [error, setError] = useState<string>()

  async function resend() {
    setBusy(true)
    setSent(false)
    setError(undefined)
    try {
      const { error, response } = await api.POST('/api/v1/auth/resend-verification')
      if (response.ok) setSent(true)
      else setError(errorKey(error))
    } catch {
      setError('errors.unknown')
    } finally {
      setBusy(false)
    }
  }

  return { busy, sent, error, resend }
}
