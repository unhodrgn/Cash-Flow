import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Navigate } from 'react-router'
import { useMe } from './useMe'

export function RequireAuth({ children }: { children: ReactNode }) {
  const { t } = useTranslation()
  const { data, isPending, isError } = useMe()
  if (isPending) return null
  // An outage is not "logged out": do not send the user to /login.
  if (isError && data === undefined) return <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
  return data ? children : <Navigate to="/login" replace />
}
