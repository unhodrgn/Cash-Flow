import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { Link, Outlet } from 'react-router'
import { LanguageSwitcher } from '@/i18n/LanguageSwitcher'
import { ThemeToggle } from '@/theme/ThemeToggle'

const queryClient = new QueryClient()

export default function App() {
  const { t } = useTranslation()
  return (
    <QueryClientProvider client={queryClient}>
      <div className="min-h-svh bg-background text-foreground">
        <header className="flex items-center justify-between gap-2 border-b px-4 py-2">
          <Link to="/" className="font-semibold">
            {t('app.title')}
          </Link>
          <div className="flex items-center gap-1">
            <ThemeToggle />
            <LanguageSwitcher />
          </div>
        </header>
        <main className="mx-auto max-w-3xl p-4">
          <Outlet />
        </main>
      </div>
    </QueryClientProvider>
  )
}
