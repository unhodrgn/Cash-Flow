import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { api } from '@/lib/api/client'
import { errorKey } from '@/lib/api/errors'

export default function ForgotPasswordPage() {
  const { t } = useTranslation()
  const [email, setEmail] = useState('')
  const [sent, setSent] = useState(false)
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setBusy(true)
    setError(undefined)
    try {
      const { data, error } = await api.POST('/api/v1/auth/forgot-password', { body: { email } })
      if (data) setSent(true)
      else setError(errorKey(error))
    } catch {
      setError('errors.unknown')
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card page className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-2xl font-bold tracking-tight">{t('auth.forgotPasswordTitle')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <p className="text-sm text-muted-foreground">{t('auth.forgotPasswordHint')}</p>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {t(error)}
          </p>
        )}
        {sent ? (
          <p role="status" className="text-sm">
            {t('auth.forgotPasswordSent')}
          </p>
        ) : (
          <form onSubmit={submit} className="flex flex-col gap-4">
            <Field label={t('auth.email')} type="email" autoComplete="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
            <Button type="submit" size="lg" disabled={busy}>
              {t('auth.forgotPasswordSubmit')}
            </Button>
          </form>
        )}
        <p className="text-sm text-muted-foreground">
          <Link to="/login" className="underline">{t('privacy.backToLogin')}</Link>
        </p>
      </CardContent>
    </Card>
  )
}
