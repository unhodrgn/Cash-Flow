import { useQuery } from '@tanstack/react-query'
import i18n, { changeLocale, type Locale } from '@/i18n'
import { api } from '@/lib/api/client'

/** The signed-in user, or `null` without a session (401). Other errors throw. */
export function useMe() {
  return useQuery({
    queryKey: ['me'],
    queryFn: async () => {
      const before = i18n.resolvedLanguage
      const { data, response } = await api.GET('/api/v1/me')
      if (response.status === 401) return null
      if (!data) throw new Error('me failed')
      // The profile's language wins, e.g. after an OAuth login or on another device, unless the
      // user picked one while this request was in flight.
      const now = i18n.resolvedLanguage
      if (now === before && data.locale !== now) await changeLocale(data.locale as Locale)
      return data
    },
    retry: false,
  })
}
