import { QueryClient, QueryClientProvider, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, Outlet, useNavigate } from 'react-router'
import { Button, buttonVariants } from '@/components/ui/button'
import { useMe } from '@/features/auth/useMe'
import { NotificationBell } from '@/features/notifications/NotificationBell'
import { api, onUnauthenticated } from '@/lib/api/client'
import { LanguageSwitcher } from '@/i18n/LanguageSwitcher'
import { ThemeToggle } from '@/theme/ThemeToggle'
import { Nav } from './Nav'

function SettingsLink() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  if (!me) return null
  return (
    <Link to="/settings" className={buttonVariants({ variant: 'ghost' })}>
      {t('settings.title')}
    </Link>
  )
}

function LogoutButton() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { data: me } = useMe()
  if (!me) return null
  async function logout() {
    try {
      await api.POST('/api/v1/auth/logout') // always 204 and clears the cookie
    } finally {
      queryClient.setQueryData(['me'], null)
      void navigate('/login')
    }
  }
  return (
    <Button variant="ghost" onClick={() => void logout().catch(() => {})}>
      {t('auth.logout')}
    </Button>
  )
}

export default function App() {
  const { t } = useTranslation()
  const [queryClient] = useState(() => new QueryClient())
  const navigate = useNavigate()
  // A request found the session gone (expired, or logged out elsewhere): back to login with a notice.
  // Only when signed in: a visitor's first /me is a 401 too.
  useEffect(
    () =>
      onUnauthenticated(() => {
        if (!queryClient.getQueryData(['me'])) return
        queryClient.setQueryData(['me'], null)
        void navigate('/login?error=unauthenticated', { replace: true })
      }),
    [queryClient, navigate],
  )
  return (
    <QueryClientProvider client={queryClient}>
      <div className="min-h-svh bg-background text-foreground">
        <header className="flex items-center justify-between gap-2 border-b px-3 py-2 sm:px-4">
          <Link to="/" className="font-semibold whitespace-nowrap">
            {t('app.title')}
          </Link>
          <div className="flex flex-wrap items-center justify-end sm:gap-1">
            <ThemeToggle />
            <NotificationBell />
            <SettingsLink />
            <LogoutButton />
            <LanguageSwitcher />
          </div>
        </header>
        <Nav />
        {/* On a phone the page ends above the fixed bar. */}
        <main className="mx-auto max-w-3xl p-4 pb-[calc(5rem+env(safe-area-inset-bottom))] md:pb-4">
          <Outlet />
        </main>
      </div>
    </QueryClientProvider>
  )
}
