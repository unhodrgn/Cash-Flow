import { Bell } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { buttonVariants } from '@/components/ui/button'
import { useMe } from '@/features/auth/useMe'
import { cn } from '@/lib/utils'
import { useNotifications } from './useNotifications'

/** Header bell icon linking to `/notifications` with an unread count badge capped at `99+`. */
export function NotificationBell() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  const { data } = useNotifications()
  if (!me) return null
  const unread = data?.unread_count ?? 0
  const label = unread > 0 ? t('notifications.bellUnread', { count: unread }) : t('notifications.title')
  return (
    <Link
      to="/notifications"
      aria-label={label}
      className={cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'relative')}
    >
      <Bell aria-hidden className="size-4" />
      {unread > 0 && (
        <span
          data-testid="unread-badge"
          className="absolute -top-0.5 -right-0.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-destructive px-1 text-[10px] leading-none font-semibold text-white"
        >
          {unread > 99 ? '99+' : unread}
        </span>
      )}
    </Link>
  )
}
