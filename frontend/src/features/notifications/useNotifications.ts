import { useQuery } from '@tanstack/react-query'
import { useMe } from '@/features/auth/useMe'
import { loaded, loading } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'

/** In-app notifications and unread count, under the `ledger` key so writes refresh the badge. */
export function useNotifications() {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'notifications'],
    queryFn: () => loaded('notifications', api.GET('/api/v1/notifications')),
    enabled: !!me,
    refetchInterval: 60_000,
    refetchOnWindowFocus: true,
    ...loading,
  })
}

export const markNotificationRead = (id: string) =>
  api.POST('/api/v1/notifications/{id}/read', { params: { path: { id } } })

export const markAllNotificationsRead = async () => {
  const { error, response } = await api.POST('/api/v1/notifications/read-all')
  return { data: response.ok ? true : undefined, error }
}
