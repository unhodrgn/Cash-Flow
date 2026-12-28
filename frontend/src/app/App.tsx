import { QueryClient, QueryClientProvider, useQueryClient } from '@tanstack/react-query'
import { Settings } from 'lucide-react'
import { Suspense, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, Outlet, useMatches, useNavigate } from 'react-router'
import { Button, buttonVariants } from '@/components/ui/button'
import { useAuthConfig } from '@/features/auth/useAuthConfig'
import { useMe } from '@/features/auth/useMe'
import { useResendVerification } from '@/features/auth/useResendVerification'
import { NotificationBell } from '@/features/notifications/NotificationBell'
import { onUnauthenticated } from '@/lib/api/client'
import { LanguageSwitcher } from '@/i18n/LanguageSwitcher'
import { cn } from '@/lib/utils'
import { ThemeToggle } from '@/theme/ThemeToggle'
import { LoadingBar } from './LoadingBar'
import { Nav } from './Nav'

/** The settings, which hold the theme, the language and log out; a visitor has the first two here. */
function HeaderButtons() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const { data: me } = useMe()
  // An unfinished entry does not outlive the session, however that ends.
  useEffect(() => {
    if (me === null) queryClient.removeQueries({ queryKey: ['draft'] })
  }, [me, queryClient])
  // Not while it loads: they would only flash.
  if (me === undefined) return null
  if (!me) {
    return (
      <>
        <ThemeToggle />
        <LanguageSwitcher />
      </>
    )
  }
  return (
    <Link to="/settings" aria-label={t('settings.title')} className={buttonVariants({ variant: 'ghost', size: 'icon' })}>
      <Settings aria-hidden className="size-5" />
    </Link>
  )
}

function VerifyEmailBanner() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  const shouldCheck = !!me && !!me.email && !me.email_verified
  const config = useAuthConfig(shouldCheck)
  const { busy, sent, error, resend } = useResendVerification()

  if (!shouldCheck || !config.email_enabled) return null

  return (
    <div className="mb-4 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-warning/40 bg-warning-soft px-3 py-2 text-sm">
      <div className="flex flex-col gap-0.5">
        <span>{t('auth.verifyBanner')}</span>
        {sent && <span role="status" className="text-xs text-muted-foreground">{t('auth.verificationSent')}</span>}
        {error && <span role="alert" className="text-xs text-destructive">{t(error)}</span>}
      </div>
      <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => void resend()}>
        {t('auth.resendVerification')}
      </Button>
    </div>
  )
}

export default function App() {
  const { t } = useTranslation()
  const [queryClient] = useState(() => {
    const client = new QueryClient()
    client.setQueryDefaults(['draft'], { gcTime: Infinity }) // nothing could load it again
    return client
  })
  const navigate = useNavigate()
  const main = useRef<HTMLElement>(null)
  const page = useMatches().at(-1)?.handle as string
  const title = `${t(page)} · ${t('app.title')}`
  useEffect(() => {
    document.title = title
  }, [title])
  // A request found the session gone (expired, or logged out elsewhere): back to login with a notice.
  // Only when signed in: a visitor's first /me is a 401 too.
  useEffect(
    () =>
      onUnauthenticated(() => {
        if (!queryClient.getQueryData(['me'])) return
        queryClient.setQueryData(['session-ended'], true)
        queryClient.setQueryData(['me'], null)
        void navigate('/login?error=unauthenticated', { replace: true })
      }),
    [queryClient, navigate],
  )
  return (
    <QueryClientProvider client={queryClient}>
      <div className="min-h-svh bg-background text-foreground">
        <LoadingBar />
        {/* Shown once it has the focus. Not by its address, which would join the history. */}
        <a
          href="#main"
          onClick={(e) => {
            e.preventDefault()
            main.current?.focus()
          }}
          className={cn(buttonVariants(), 'fixed top-2 left-2 z-20 not-focus:sr-only')}
        >
          {t('nav.skip')}
        </a>
        <header className="md:border-b">
          <div className="mx-auto flex max-w-3xl items-center justify-between gap-2 px-4 py-2">
            <Link to="/" className="flex h-11 items-center font-semibold whitespace-nowrap">
              {t('app.title')}
            </Link>
            <div className="flex flex-wrap items-center justify-end sm:gap-1">
              <NotificationBell />
              <HeaderButtons />
            </div>
          </div>
        </header>
        <Nav />
        {/* On a phone the page ends above the fixed bar. */}
        <main id="main" ref={main} tabIndex={-1} className="mx-auto max-w-3xl p-4 pb-[calc(5rem+env(safe-area-inset-bottom))] md:pb-4 outline-none">
          <VerifyEmailBanner />
          <Suspense fallback={null}>
            <Outlet />
          </Suspense>
        </main>
      </div>
    </QueryClientProvider>
  )
}
