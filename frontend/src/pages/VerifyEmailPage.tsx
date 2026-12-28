import { useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useSearchParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { useMe } from '@/features/auth/useMe'
import { api } from '@/lib/api/client'
import { errorKey } from '@/lib/api/errors'

export default function VerifyEmailPage() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  const queryClient = useQueryClient()
  const { data: me } = useMe()
  const token = params.get('token')?.trim() ?? ''
  const [done, setDone] = useState(false)
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)

  // Requires an explicit button press so email link-scanners cannot burn the one-time token on GET.
  async function verify() {
    setBusy(true)
    setError(undefined)
    try {
      const { data, error } = await api.POST('/api/v1/auth/verify-email', { body: { token } })
      if (data) {
        setDone(true)
        await queryClient.invalidateQueries({ queryKey: ['me'] })
      } else {
        setError(errorKey(error))
      }
    } catch {
      setError('errors.unknown')
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card page className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-2xl font-bold tracking-tight">{t('auth.verifyEmailTitle')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {!token ? (
          <p role="alert" className="text-sm text-destructive">
            {t('errors.token_invalid')}
          </p>
        ) : done ? (
          <p role="status" className="text-sm">
            {t('auth.verifyEmailDone')}
          </p>
        ) : (
          <>
            <p className="text-sm text-muted-foreground">{t('auth.verifyEmailHint')}</p>
            {error && (
              <p role="alert" className="text-sm text-destructive">
                {t(error)}
              </p>
            )}
            <Button type="button" size="lg" disabled={busy} onClick={() => void verify()}>
              {t('auth.verifyEmailButton')}
            </Button>
          </>
        )}
        <p className="text-sm text-muted-foreground">
          <Link to={me ? '/' : '/login'} className="underline">
            {me ? t('app.title') : t('privacy.backToLogin')}
          </Link>
        </p>
      </CardContent>
    </Card>
  )
}
