import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, Navigate, useSearchParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { OAuthButtons } from '@/features/auth/OAuthButtons'
import { PasswordField } from '@/features/auth/PasswordField'
import { safeNextPath } from '@/features/auth/safeNextPath'
import { useAuthConfig } from '@/features/auth/useAuthConfig'
import { useMe } from '@/features/auth/useMe'
import { useAuthSubmit } from '@/features/auth/useAuthSubmit'
import { api } from '@/lib/api/client'

export default function LoginPage() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  const { data: me } = useMe()
  const config = useAuthConfig()
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const next = safeNextPath(params.get('next'))
  const { submit, error, busy } = useAuthSubmit(
    () => api.POST('/api/v1/auth/login', { body: { email, password } }),
    next,
  )

  // Redirected back from OAuth: /login?error=<code>&provider=<google|kakao>
  const oauthCode = params.get('error')
  const provider = params.get('provider') === 'kakao' ? 'Kakao' : 'Google'
  const message = error
    ? t(error)
    : oauthCode && t(`errors.${oauthCode}`, { provider, defaultValue: t('errors.unknown') })
  const resetDone = !message && params.get('reset') === '1'

  if (me) return <Navigate to={next} replace />

  return (
    <Card page className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-2xl font-bold tracking-tight">{t('auth.login')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {message && (
          <p role="alert" className="text-sm text-destructive">
            {message}
          </p>
        )}
        {resetDone && (
          <p role="status" className="text-sm">
            {t('auth.passwordResetDone')}
          </p>
        )}
        <form onSubmit={submit} className="flex flex-col gap-4">
          <Field label={t('auth.email')} type="email" autoComplete="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
          <PasswordField label={t('auth.password')} autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} />
          <Button type="submit" size="lg" disabled={busy}>
            {t('auth.login')}
          </Button>
        </form>
        {config.email_enabled && (
          <p className="text-sm text-muted-foreground">
            <Link to="/forgot-password" className="underline">{t('auth.forgotPassword')}</Link>
          </p>
        )}
        <OAuthButtons />
        <p className="text-sm text-muted-foreground">
          {config.signup_mode === 'public' ? t('auth.noAccountPublic') : t('auth.noAccount')}{' '}
          <Link to="/signup" className="underline">{t('auth.signup')}</Link>
        </p>
        <p className="text-sm text-muted-foreground">
          <Link to="/privacy" className="underline">{t('privacy.title')}</Link>
        </p>
      </CardContent>
    </Card>
  )
}
