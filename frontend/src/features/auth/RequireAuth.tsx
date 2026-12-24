import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Navigate, useLocation } from 'react-router'
import { useMe } from './useMe'

export function RequireAuth({ children }: { children: ReactNode }) {
  const { t } = useTranslation()
  const location = useLocation()
  const { data, isPending, isError } = useMe()
  if (isPending) return null
  // An outage is not "logged out": do not send the user to /login.
  if (isError && data === undefined) return <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
  if (data) return children
  // Preserve deep-link only for friend link invites so logout never leaks the prior user's page on a shared device.
  const to =
    location.pathname === '/people/link'
      ? `/login?next=${encodeURIComponent(location.pathname + location.search)}`
      : '/login'
  return <Navigate to={to} replace />
}
