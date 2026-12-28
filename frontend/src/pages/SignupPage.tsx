import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, Navigate, useSearchParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { OAuthButtons } from '@/features/auth/OAuthButtons'
import { PasswordField } from '@/features/auth/PasswordField'
import { useAuthConfig } from '@/features/auth/useAuthConfig'
import { useMe } from '@/features/auth/useMe'
import { useAuthSubmit } from '@/features/auth/useAuthSubmit'
import { currencies } from '@/i18n/options'
import { api } from '@/lib/api/client'

const defaultCurrency: Record<string, string> = { vi: 'VND', ko: 'KRW', zh: 'CNY', en: 'USD' }

export default function SignupPage() {
  const { t, i18n } = useTranslation()
  const [params] = useSearchParams()
  const { data: me } = useMe()
  const config = useAuthConfig()
  const needsInvite = config.signup_mode === 'invite_only'
  const [invite, setInvite] = useState(params.get('invite') ?? '')
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [displayName, setDisplayName] = useState('')
  // undefined until the user picks one, so it follows the language.
  const [picked, setPicked] = useState<string>()
  const currency = picked ?? defaultCurrency[i18n.resolvedLanguage ?? 'en'] ?? 'USD'

  const { submit, error, fields, busy } = useAuthSubmit(() =>
    api.POST('/api/v1/auth/signup', {
      body: {
        invite_code: needsInvite ? invite.trim() : undefined,
        email,
        password,
        display_name: displayName,
        locale: i18n.resolvedLanguage ?? 'en',
        base_currency: currency,
        timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      },
    }),
  )

  if (me) return <Navigate to="/" replace />

  return (
    <Card page className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-2xl font-bold tracking-tight">{t('auth.signup')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {t(error)}
          </p>
        )}
        <form onSubmit={submit} className="flex flex-col gap-4">
          {needsInvite && (
            <Field label={t('auth.inviteCode')} autoComplete="off" required value={invite} onChange={(e) => setInvite(e.target.value)} />
          )}
          <Field label={t('auth.displayName')} autoComplete="name" required maxLength={100} value={displayName} onChange={(e) => setDisplayName(e.target.value)} error={fields.display_name} />
          <Field label={t('auth.email')} type="email" autoComplete="email" required value={email} onChange={(e) => setEmail(e.target.value)} error={fields.email} />
          <PasswordField label={t('auth.password')} autoComplete="new-password" required minLength={10} maxLength={128} hint={t('auth.passwordHint')} value={password} onChange={(e) => setPassword(e.target.value)} error={fields.password} />
          <SelectField label={t('auth.baseCurrency')} value={currency} onChange={(e) => setPicked(e.target.value)} options={currencies.map((c) => ({ value: c, label: c }))} />
          <Button type="submit" size="lg" disabled={busy}>
            {t('auth.signup')}
          </Button>
        </form>
        <OAuthButtons invite={needsInvite ? invite.trim() : undefined} />
        <div className="flex items-center justify-between gap-2 text-sm text-muted-foreground">
          <Link to="/login" className="underline">{t('auth.login')}</Link>
          <Link to="/privacy" className="underline">{t('privacy.title')}</Link>
        </div>
      </CardContent>
    </Card>
  )
}
