import { useQueryClient } from '@tanstack/react-query'
import { ArrowLeftRight, ChevronRight, ReceiptText, Tag } from 'lucide-react'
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
import { useResendVerification } from '@/features/auth/useResendVerification'
import { changeLocale, locales, type Locale } from '@/i18n'
import { currencies, localeNames } from '@/i18n/options'
import { api } from '@/lib/api/client'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import { useTheme, type Theme } from '@/theme/ThemeProvider'

type Me = components['schemas']['Me']

const providers = [
  { id: 'google', name: 'Google' },
  { id: 'kakao', name: 'Kakao' },
] as const

const pages = [
  ['/bills', 'bills.title', ReceiptText],
  ['/categories', 'categoriesPage.title', Tag],
  ['/rates', 'rates.title', ArrowLeftRight],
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
  [me.display_name, me.base_currency, me.timezone, me.daily_reminder_enabled, me.daily_reminder_hour].join('|')

const hours = Array.from({ length: 24 }, (_, h) => ({
  value: String(h),
  label: `${String(h).padStart(2, '0')}:00`,
}))

// The saved key lives in the page: saving changes `me`, which remounts the form. A later change
// (e.g. on another device) gives a new key, which hides "Saved".
function SettingsForm({ me, saved, setSavedKey }: { me: Me; saved: boolean; setSavedKey: (key?: string) => void }) {
  const { t } = useTranslation()
  const [, setSearchParams] = useSearchParams()
  const queryClient = useQueryClient()
  const [name, setName] = useState(me.display_name)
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
          locale: me.locale,
          base_currency: currency,
          timezone,
          daily_reminder_enabled: dailyReminderEnabled,
          daily_reminder_hour: Number(dailyReminderHour),
        },
      })
      if (data) {
        queryClient.setQueryData(['me'], data)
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
      <SelectField error={fields.base_currency} label={t('settings.baseCurrency')} value={currency} onChange={(e) => setCurrency(e.target.value)} options={currencies.map((c) => ({ value: c, label: c }))} />
      <SelectField error={fields.timezone} label={t('settings.timezone')} value={timezone} onChange={(e) => setTimezone(e.target.value)} options={zones.map((z) => ({ value: z, label: z }))} />
      <label htmlFor="daily-reminder-enabled" className="flex min-h-11 items-center gap-2 text-sm">
        <input
          id="daily-reminder-enabled"
          type="checkbox"
          className="size-4 accent-primary-text"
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
      <Button type="submit" size="lg" disabled={busy}>{t('settings.save')}</Button>
    </form>
  )
}

export default function SettingsPage() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { data: me } = useMe()
  const { theme, setTheme } = useTheme()
  const authConfig = useAuthConfig()
  const [savedKey, setSavedKey] = useState<string>()
  const [localeBusy, setLocaleBusy] = useState(false)
  const [localeError, setLocaleError] = useState<string>()
  const {
    busy: resendBusy,
    sent: resendSent,
    error: resendError,
    resend: resendVerification,
  } = useResendVerification()
  if (!me) return null // RequireAuth guards this page

  const visibleProviders = providers.filter(
    (p) =>
      me.identities.includes(p.id) ||
      (p.id === 'google' ? authConfig.google_enabled : authConfig.kakao_enabled),
  )

  async function logout(path: '/api/v1/auth/logout' | '/api/v1/auth/logout-all') {
    try {
      await api.POST(path) // always 204 and clears the cookie
    } finally {
      queryClient.setQueryData(['me'], null)
      void navigate('/login')
    }
  }

  async function updateLanguage(nextLocale: Locale) {
    if (!me || nextLocale === me.locale) return
    const prevLocale = me.locale as Locale
    setLocaleBusy(true)
    setLocaleError(undefined)
    await changeLocale(nextLocale)
    try {
      const { data, error } = await api.PATCH('/api/v1/me', { body: { locale: nextLocale } })
      if (data) {
        queryClient.setQueryData(['me'], data)
      } else {
        await changeLocale(prevLocale)
        setLocaleError(errorKey(error))
      }
    } catch {
      await changeLocale(prevLocale)
      setLocaleError('errors.unknown')
    } finally {
      setLocaleBusy(false)
    }
  }

  return (
    <Card page className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-2xl font-bold tracking-tight">{t('settings.title')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <Notice />
        <nav aria-label={t('settings.title')} className="flex flex-col">
          {pages.map(([to, label, Icon]) => (
            <Link key={to} to={to} className={cn(buttonVariants({ variant: 'ghost' }), '-mx-2 h-14 justify-start gap-3 px-2 text-base')}>
              <span className="flex size-10 items-center justify-center rounded-full bg-secondary text-secondary-foreground"><Icon aria-hidden className="size-5" /></span>
              <span className="flex-1">{t(label)}</span>
              <ChevronRight aria-hidden className="text-muted-foreground" />
            </Link>
          ))}
        </nav>
        <SelectField label={t('settings.theme')} value={theme} onChange={(e) => setTheme(e.target.value as Theme)} options={(['light', 'dark', 'system'] as const).map((value) => ({ value, label: t(`theme.${value}`) }))} />
        <div className="flex flex-col gap-1.5">
          <SelectField
            label={t('settings.language')}
            value={me.locale}
            disabled={localeBusy}
            onChange={(e) => void updateLanguage(e.target.value as Locale)}
            options={locales.map((l) => ({ value: l, label: localeNames[l] }))}
          />
          {localeError && <p role="alert" className="text-sm text-destructive">{t(localeError)}</p>}
        </div>
        <SettingsForm saved={savedKey === formKey(me)} setSavedKey={setSavedKey} key={formKey(me)} me={me} />
        {me.email && (
          <section className="flex flex-col gap-2">
            <h2 className="text-lg font-semibold">{t('auth.email')}</h2>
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
        {visibleProviders.length > 0 && (
          <section className="flex flex-col gap-2">
            <h2 className="text-lg font-semibold">{t('settings.linkedLogins')}</h2>
            {visibleProviders.map((p) => (
              <div key={p.id} className="flex items-center justify-between gap-2">
                <span>{p.name}</span>
                {me.identities.includes(p.id) ? (
                  <span className="text-sm text-muted-foreground">{t('settings.linked')}</span>
                ) : (
                  <a href={oauthStartUrl(p.id, 'link')} className={cn(buttonVariants({ variant: 'outline' }))}>
                    {t('settings.link')}
                  </a>
                )}
              </div>
            ))}
          </section>
        )}
        <Link to="/privacy" className={cn(buttonVariants({ variant: 'outline' }))}>
          {t('privacy.title')}
        </Link>
        <Button variant="outline" onClick={() => void logout('/api/v1/auth/logout').catch(() => {})}>
          {t('auth.logout')}
        </Button>
        <Button variant="outline" onClick={() => void logout('/api/v1/auth/logout-all').catch(() => {})}>
          {t('auth.logoutAll')}
        </Button>
        <ExportSection />
        <DeleteAccountSection me={me} />
      </CardContent>
    </Card>
  )
}
