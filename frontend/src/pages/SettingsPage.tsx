import { useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useNavigate, useSearchParams } from 'react-router'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { DeleteAccountSection } from '@/features/auth/DeleteAccountSection'
import { ExportSection } from '@/features/data/ExportSection'
import { Field } from '@/features/auth/Field'
import { oauthStartUrl } from '@/features/auth/oauthUrl'
import { SelectField } from '@/features/auth/SelectField'
import { useAuthConfig } from '@/features/auth/useAuthConfig'
import { useMe } from '@/features/auth/useMe'
import { changeLocale, locales, type Locale } from '@/i18n'
import { currencies, localeNames } from '@/i18n/options'
import { api } from '@/lib/api/client'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'

type Me = components['schemas']['Me']

const providers = [
  { id: 'google', name: 'Google' },
  { id: 'kakao', name: 'Kakao' },
] as const

function Notice() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  const provider = providers.find((p) => p.id === params.get('provider') || p.id === params.get('linked'))?.name ?? ''
  const code = params.get('error')
  if (params.get('welcome')) return <p role="status" className="text-sm">{t('settings.welcome')}</p>
  if (params.get('linked')) return <p role="status" className="text-sm">{t('settings.linkedNow', { provider })}</p>
  if (code) return <p role="alert" className="text-sm text-destructive">{t(errorKey({ error: { code } }), { provider })}</p>
  return null
}

// The form remounts whenever these change, so it always shows the saved profile.
const formKey = (me: Me) =>
  [me.display_name, me.locale, me.base_currency, me.timezone, me.daily_reminder_enabled, me.daily_reminder_hour].join('|')

const hours = Array.from({ length: 24 }, (_, h) => ({
  value: String(h),
  label: `${String(h).padStart(2, '0')}:00`,
}))

// The saved key lives in the page: saving changes `me`, which remounts the form. A later change
// (e.g. the header's language switch) gives a new key, which hides "Saved".
function SettingsForm({ me, saved, setSavedKey }: { me: Me; saved: boolean; setSavedKey: (key?: string) => void }) {
  const { t } = useTranslation()
  const [, setSearchParams] = useSearchParams()
  const queryClient = useQueryClient()
  const [name, setName] = useState(me.display_name)
  const [locale, setLocale] = useState(me.locale)
  const [currency, setCurrency] = useState(me.base_currency)
  const [timezone, setTimezone] = useState(me.timezone)
  const [dailyReminderEnabled, setDailyReminderEnabled] = useState(me.daily_reminder_enabled)
  const [dailyReminderHour, setDailyReminderHour] = useState(String(me.daily_reminder_hour))
  const [error, setError] = useState<string>()
  const [fields, setFields] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState(false)
  // The saved zone is listed even if this engine does not know it (e.g. `UTC`).
  const zones = Intl.supportedValuesOf('timeZone')
  if (!zones.includes(me.timezone)) zones.push(me.timezone)

  async function save(e: React.SyntheticEvent) {
    e.preventDefault()
    setBusy(true)
    setSavedKey(undefined)
    setError(undefined)
    setFields({})
    try {
      const { data, error } = await api.PATCH('/api/v1/me', {
        body: {
          display_name: name,
          locale,
          base_currency: currency,
          timezone,
          daily_reminder_enabled: dailyReminderEnabled,
          daily_reminder_hour: Number(dailyReminderHour),
        },
      })
      if (data) {
        queryClient.setQueryData(['me'], data)
        await changeLocale(data.locale as Locale)
        setSavedKey(formKey(data))
        setSearchParams({}, { replace: true }) // drop the OAuth notice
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
    <form onSubmit={save} className="flex flex-col gap-4">
      <Field label={t('auth.displayName')} autoComplete="name" required maxLength={100} value={name} onChange={(e) => setName(e.target.value)} error={fields.display_name} />
      <SelectField error={fields.locale} label={t('settings.language')} value={locale} onChange={(e) => setLocale(e.target.value)} options={locales.map((l) => ({ value: l, label: localeNames[l] }))} />
      <SelectField error={fields.base_currency} label={t('settings.baseCurrency')} value={currency} onChange={(e) => setCurrency(e.target.value)} options={currencies.map((c) => ({ value: c, label: c }))} />
      <SelectField error={fields.timezone} label={t('settings.timezone')} value={timezone} onChange={(e) => setTimezone(e.target.value)} options={zones.map((z) => ({ value: z, label: z }))} />
      <label htmlFor="daily-reminder-enabled" className="flex items-center gap-2 text-sm">
        <input
          id="daily-reminder-enabled"
          type="checkbox"
          className="size-4 accent-primary"
          checked={dailyReminderEnabled}
          onChange={(e) => setDailyReminderEnabled(e.target.checked)}
        />
        <span>{t('settings.dailyReminder')}</span>
      </label>
      <SelectField
        error={fields.daily_reminder_hour}
        label={t('settings.dailyReminderHour')}
        value={dailyReminderHour}
        disabled={!dailyReminderEnabled}
        onChange={(e) => setDailyReminderHour(e.target.value)}
        options={hours}
      />
      {error && <p role="alert" className="text-sm text-destructive">{t(error)}</p>}
      {saved && <p role="status" className="text-sm">{t('settings.saved')}</p>}
      <Button type="submit" disabled={busy}>{t('settings.save')}</Button>
    </form>
  )
}

export default function SettingsPage() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { data: me } = useMe()
  const authConfig = useAuthConfig(!!me && !!me.email && !me.email_verified)
  const [savedKey, setSavedKey] = useState<string>()
  const [resendBusy, setResendBusy] = useState(false)
  const [resendSent, setResendSent] = useState(false)
  const [resendError, setResendError] = useState<string>()
  if (!me) return null // RequireAuth guards this page

  async function resendVerification() {
    setResendBusy(true)
    setResendSent(false)
    setResendError(undefined)
    try {
      const { error, response } = await api.POST('/api/v1/auth/resend-verification')
      if (response.ok) setResendSent(true)
      else setResendError(errorKey(error))
    } catch {
      setResendError('errors.unknown')
    } finally {
      setResendBusy(false)
    }
  }

  async function logoutAll() {
    try {
      await api.POST('/api/v1/auth/logout-all') // always 204 and clears the cookie
    } finally {
      queryClient.setQueryData(['me'], null)
      void navigate('/login')
    }
  }

  return (
    <Card className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-lg font-medium">{t('settings.title')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <Notice />
        <SettingsForm saved={savedKey === formKey(me)} setSavedKey={setSavedKey} key={formKey(me)} me={me} />
        {me.email && (
          <section className="flex flex-col gap-2">
            <h2 className="font-medium">{t('auth.email')}</h2>
            <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
              <span className="wrap-anywhere">{me.email}</span>
              <span className="text-muted-foreground">
                {me.email_verified ? t('settings.emailVerified') : t('settings.emailUnverified')}
              </span>
            </div>
            {!me.email_verified && authConfig.email_enabled && (
              <div className="flex flex-col gap-1">
                <Button type="button" variant="outline" size="sm" disabled={resendBusy} onClick={() => void resendVerification()}>
                  {t('auth.resendVerification')}
                </Button>
                {resendSent && <p role="status" className="text-xs text-muted-foreground">{t('auth.verificationSent')}</p>}
                {resendError && <p role="alert" className="text-xs text-destructive">{t(resendError)}</p>}
              </div>
            )}
          </section>
        )}
        <section className="flex flex-col gap-2">
          <h2 className="font-medium">{t('settings.linkedLogins')}</h2>
          {providers.map((p) => (
            <div key={p.id} className="flex items-center justify-between gap-2">
              <span>{p.name}</span>
              {me.identities.includes(p.id) ? (
                <span className="text-sm text-muted-foreground">{t('settings.linked')}</span>
              ) : (
                <a href={oauthStartUrl(p.id, 'link')} className={buttonVariants({ variant: 'outline' })}>
                  {t('settings.link')}
                </a>
              )}
            </div>
          ))}
        </section>
        <Link to="/categories" className={buttonVariants({ variant: 'outline' })}>
          {t('categoriesPage.title')}
        </Link>
        <Link to="/bills" className={buttonVariants({ variant: 'outline' })}>
          {t('bills.title')}
        </Link>
        <Link to="/rates" className={buttonVariants({ variant: 'outline' })}>
          {t('rates.title')}
        </Link>
        <Link to="/privacy" className={buttonVariants({ variant: 'outline' })}>
          {t('privacy.title')}
        </Link>
        <Button variant="outline" onClick={() => void logoutAll().catch(() => {})}>
          {t('auth.logoutAll')}
        </Button>
        <ExportSection />
        <DeleteAccountSection me={me} />
      </CardContent>
    </Card>
  )
}
