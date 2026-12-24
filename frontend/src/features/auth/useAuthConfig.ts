import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'

export type AuthConfig = components['schemas']['AuthConfigResponse']

const fallbackConfig: AuthConfig = {
  signup_mode: 'invite_only',
  google_enabled: true,
  kakao_enabled: true,
  email_enabled: false,
}

export function useAuthConfig(enabled = true) {
  const query = useQuery({
    queryKey: ['auth-config'],
    queryFn: async () => {
      const { data } = await api.GET('/api/v1/auth/config')
      return data ?? fallbackConfig
    },
    enabled,
    staleTime: 5 * 60_000,
    retry: false,
  })
  return query.data ?? fallbackConfig
}
