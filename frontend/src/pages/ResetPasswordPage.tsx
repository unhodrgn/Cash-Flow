import { useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useNavigate, useSearchParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { PasswordField } from '@/features/auth/PasswordField'
import { api } from '@/lib/api/client'
import { errorFields, errorKey } from '@/lib/api/errors'

export default function ResetPasswordPage() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const urlToken = params.get('token')?.trim() ?? ''
  const [token, setToken] = useState(urlToken)
  const [password, setPassword] = useState('')
  const [error, setError] = useState<string>()
  const [fields, setFields] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState(false)

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setBusy(true)
    setError(undefined)
    setFields({})
    try {
      const { data, error } = await api.POST('/api/v1/auth/reset-password', {
        body: { token: token.trim(), password },
      })
      if (data) {
        queryClient.setQueryData(['me'], null)
        void navigate('/login?reset=1', { replace: true })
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

  return (
    <Card page className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-2xl font-bold tracking-tight">{t('auth.resetPasswordTitle')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {t(error)}
          </p>
        )}
        <form onSubmit={submit} className="flex flex-col gap-4">
          {!urlToken && (
            <Field label={t('auth.resetToken')} autoComplete="off" required value={token} onChange={(e) => setToken(e.target.value)} />
          )}
          <PasswordField
            label={t('auth.newPassword')}
            autoComplete="new-password"
            required
            minLength={10}
            maxLength={128}
            hint={t('auth.passwordHint')}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            error={fields.password}
          />
          <Button type="submit" size="lg" disabled={busy}>
            {t('auth.resetPasswordSubmit')}
          </Button>
        </form>
        <p className="text-sm text-muted-foreground">
          <Link to="/login" className="underline">{t('privacy.backToLogin')}</Link>
        </p>
      </CardContent>
    </Card>
  )
}
