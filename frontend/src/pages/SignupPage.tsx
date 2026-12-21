import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, Navigate, useSearchParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Field } from '@/features/auth/Field'
import { OAuthButtons } from '@/features/auth/OAuthButtons'
import { useMe } from '@/features/auth/useMe'
import { useAuthSubmit } from '@/features/auth/useAuthSubmit'
import { api } from '@/lib/api/client'

const currencies = ['KRW', 'VND', 'CNY', 'USD']
const defaultCurrency: Record<string, string> = { vi: 'VND', ko: 'KRW', zh: 'CNY', en: 'USD' }

export default function SignupPage() {
  const { t, i18n } = useTranslation()
  const [params] = useSearchParams()
  const { data: me } = useMe()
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
        invite_code: invite.trim(),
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
    <Card className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-lg font-medium">{t('auth.signup')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {t(error)}
          </p>
        )}
        <form onSubmit={submit} className="flex flex-col gap-4">
          <Field label={t('auth.inviteCode')} autoComplete="off" required value={invite} onChange={(e) => setInvite(e.target.value)} />
          <Field label={t('auth.displayName')} autoComplete="name" required maxLength={100} value={displayName} onChange={(e) => setDisplayName(e.target.value)} error={fields.display_name} />
          <Field label={t('auth.email')} type="email" autoComplete="email" required value={email} onChange={(e) => setEmail(e.target.value)} error={fields.email} />
          <Field label={t('auth.password')} type="password" autoComplete="new-password" required minLength={10} maxLength={128} hint={t('auth.passwordHint')} value={password} onChange={(e) => setPassword(e.target.value)} error={fields.password} />
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="base_currency">{t('auth.baseCurrency')}</Label>
            <select
              id="base_currency"
              value={currency}
              onChange={(e) => setPicked(e.target.value)}
              className="h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-base md:text-sm dark:bg-input/30"
            >
              {currencies.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          </div>
          <Button type="submit" disabled={busy}>
            {t('auth.signup')}
          </Button>
        </form>
        <OAuthButtons invite={invite.trim()} />
        <p className="text-sm text-muted-foreground">
          <Link to="/login" className="underline">{t('auth.login')}</Link>
        </p>
      </CardContent>
    </Card>
  )
}
