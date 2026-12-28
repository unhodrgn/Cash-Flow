import { ChartColumn, House, ReceiptText, Users, Wallet } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { NavLink } from 'react-router'
import { useMe } from '@/features/auth/useMe'

const links = [
  { to: '/', label: 'nav.home', Icon: House },
  { to: '/entries', label: 'entry.list', Icon: ReceiptText },
  { to: '/accounts', label: 'nav.accounts', Icon: Wallet },
  { to: '/people', label: 'nav.people', Icon: Users },
  { to: '/reports', label: 'nav.reports', Icon: ChartColumn },
]

/** Main menu: a fixed bar at the bottom of a phone, under the header on wider screens. */
export function Nav() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  if (!me) return null
  return (
    <nav
      aria-label={t('nav.label')}
      className="fixed inset-x-0 bottom-0 z-10 border-t bg-background pb-[env(safe-area-inset-bottom)] md:static md:border-t-0 md:border-b md:bg-muted/30 md:pb-0"
    >
      <div className="flex w-full md:mx-auto md:max-w-3xl md:px-1">
        {links.map(({ to, label, Icon }) => (
          <NavLink
            key={to}
            to={to}
            end={to === '/'}
            className="press flex h-14 flex-1 flex-col items-center justify-center gap-1 text-xs text-muted-foreground aria-[current=page]:font-medium aria-[current=page]:text-primary-text md:h-11 md:flex-none md:flex-row md:gap-2 md:px-3 md:text-sm"
          >
            <Icon aria-hidden className="size-5 md:size-4" />
            {t(label)}
          </NavLink>
        ))}
      </div>
    </nav>
  )
}
