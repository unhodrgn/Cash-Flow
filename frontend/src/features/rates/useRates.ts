import { useQuery } from '@tanstack/react-query'
import { useMe } from '@/features/auth/useMe'
import { loaded, loading, useLedgerQuery } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'

export function useRates(on: string) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'rates', me?.base_currency, on],
    queryFn: () => loaded('rates', api.GET('/api/v1/rates', { params: { query: { on } } })),
    enabled: !!me,
    ...loading,
  })
}

export const useOwnRates = () => useLedgerQuery('own-rates', () => api.GET('/api/v1/rates/own'))

export type ConvertParams = { amount_minor: number; from: string; to: string; on: string }

export function useConvert(params?: ConvertParams) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'convert', params],
    queryFn: () => loaded('convert', api.GET('/api/v1/rates/convert', { params: { query: params! } })),
    enabled: !!me && !!params,
    ...loading,
  })
}

export const saveOwnRate = (body: components['schemas']['SaveOwnRate']) => api.PUT('/api/v1/rates/own', { body })

export async function deleteOwnRate(id: string) {
  const { error, response } = await api.DELETE('/api/v1/rates/own/{id}', { params: { path: { id } } })
  // 204 No Content has no JSON body; return a truthy value so `useLedgerForm.save` treats it as success.
  return { data: response.ok ? true : undefined, error, response }
}
