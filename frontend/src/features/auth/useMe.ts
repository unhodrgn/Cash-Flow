import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api/client'

/** The signed-in user, or `null` without a session (401). Other errors throw. */
export function useMe() {
  return useQuery({
    queryKey: ['me'],
    queryFn: async () => {
      const { data, response } = await api.GET('/api/v1/me')
      if (response.status === 401) return null
      if (!data) throw new Error('me failed')
      return data
    },
    retry: false,
  })
}
