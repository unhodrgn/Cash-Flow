import { useQuery } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { api } from '@/lib/api/client'
import { cn } from '@/lib/utils'

export function HealthBadge() {
  const { t } = useTranslation()
  const { data, isError } = useQuery({
    queryKey: ['health'],
    queryFn: async () => {
      const { data, error } = await api.GET('/api/v1/health')
      if (error || !data) throw new Error('health check failed')
      return data
    },
    retry: 1,
  })

  if (!data && !isError) return null
  const ok = !isError && data?.status === 'ok'

  return (
    <span role="status" className="inline-flex items-center gap-2 rounded-full border px-3 py-1 text-sm">
      <span aria-hidden className={cn('size-2 rounded-full', ok ? 'bg-green-500' : 'bg-red-500')} />
      {t(ok ? 'health.ok' : 'health.unavailable')}
    </span>
  )
}
