import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { useMe } from '@/features/auth/useMe'
import { loaded, loading, newKey, useLedgerQuery } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']

export function useBudgets(month: string) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'budgets', me?.base_currency, month],
    queryFn: () => loaded('budgets', api.GET('/api/v1/budgets', { params: { query: { month } } })),
    enabled: !!me,
    ...loading,
  })
}

export const upsertBudget = (body: Schemas['UpsertBudget']) => api.PUT('/api/v1/budgets', { body })

export const deleteBudget = async (query: { category_key: string; currency: string; month: string }) => {
  const { error, response } = await api.DELETE('/api/v1/budgets', { params: { query } })
  return { data: response.ok ? true : undefined, error }
}

export const useBills = () => useLedgerQuery('bills', () => api.GET('/api/v1/bills'))

export const createBill = (body: Schemas['CreateBill']) => api.POST('/api/v1/bills', { body })

export const updateBill = (id: string, body: Schemas['UpdateBill']) =>
  api.PUT('/api/v1/bills/{id}', { params: { path: { id } }, body })

export const deleteBill = async (id: string) => {
  const { error, response } = await api.DELETE('/api/v1/bills/{id}', { params: { path: { id } } })
  return { data: response.ok ? true : undefined, error }
}

export const skipBill = (id: string) => api.POST('/api/v1/bills/{id}/skip', { params: { path: { id } } })

export function useForecast(days: number) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'forecast', me?.base_currency, days],
    queryFn: () => loaded('forecast', api.GET('/api/v1/reports/forecast', { params: { query: { days } } })),
    enabled: !!me,
    ...loading,
  })
}

export const usePlannedItems = () => useLedgerQuery('planned-items', () => api.GET('/api/v1/planned-items'))

export const createPlannedItem = (body: Schemas['CreatePlannedItem']) => api.POST('/api/v1/planned-items', { body })

export const updatePlannedItem = (id: string, body: Schemas['UpdatePlannedItem']) =>
  api.PUT('/api/v1/planned-items/{id}', { params: { path: { id } }, body })

export const deletePlannedItem = async (id: string) => {
  const { error, response } = await api.DELETE('/api/v1/planned-items/{id}', { params: { path: { id } } })
  return { data: response.ok ? true : undefined, error }
}

/** Records a recurring bill payment with a stable idempotency key across retries. */
export function usePayBill() {
  const [key, setKey] = useState(newKey)
  async function pay(id: string, body: Schemas['PayBill']) {
    const { data, error, response } = await api.POST('/api/v1/bills/{id}/pay', {
      params: { path: { id }, header: { 'Idempotency-Key': key } },
      body,
    })
    if (data || error?.error.code === 'idempotency_key_reused') setKey(newKey())
    return { data, error, replayed: response.status === 200 }
  }
  return { pay }
}
