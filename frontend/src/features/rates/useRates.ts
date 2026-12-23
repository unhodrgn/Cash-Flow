import { useLedgerQuery } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'

export const useRates = (on: string) =>
  useLedgerQuery(`rates ${on}`, () => api.GET('/api/v1/rates', { params: { query: { on } } }))

export const useOwnRates = () => useLedgerQuery('own-rates', () => api.GET('/api/v1/rates/own'))

export const saveOwnRate = (body: components['schemas']['SaveOwnRate']) => api.PUT('/api/v1/rates/own', { body })

export async function deleteOwnRate(id: string) {
  const { error, response } = await api.DELETE('/api/v1/rates/own/{id}', { params: { path: { id } } })
  // 204 No Content has no JSON body; return a truthy value so `useLedgerForm.save` treats it as success.
  return { data: response.ok ? true : undefined, error, response }
}
