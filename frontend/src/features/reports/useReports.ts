import { useQueries, useQuery } from '@tanstack/react-query'
import { useSearchParams } from 'react-router'
import { useMe } from '@/features/auth/useMe'
import { loaded, loading } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'
import { addMonths, rangeOf } from './months'

/** The month in the address, the running one if there is none or it is outside range. */
export function useMonth(today: string, allowFuture = false) {
  const [params, setParams] = useSearchParams()
  const current = today.slice(0, 7)
  const asked = params.get('month') ?? ''
  const valid = /^[12]\d{3}-(0[1-9]|1[0-2])$/.test(asked)
  const month = valid && (allowFuture || asked < current) ? asked : current
  return { month, current, go: (n: number) => setParams({ month: addMonths(month, n) }) }
}

/** The cash flow of each month. `data` only when every month is there, so a missing one never reads as 0. */
export function useCashFlow(months: string[]) {
  const { data: me } = useMe()
  const queries = useQueries({
    queries: months.map((month) => ({
      queryKey: ['ledger', me?.id, 'cash-flow', me?.base_currency, month],
      queryFn: () => loaded('cash flow', api.GET('/api/v1/reports/cash-flow', { params: { query: rangeOf(month) } })),
      enabled: !!me,
      ...loading,
    })),
  })
  const data = queries.map((q) => q.data).filter((d) => d !== undefined)
  return {
    data: data.length === months.length ? data : undefined,
    isPending: queries.some((q) => q.isPending),
    isError: queries.some((q) => q.isError),
  }
}

export function useConsumption(range: { from: string; to: string }) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'consumption', me?.base_currency, range.from, range.to],
    queryFn: () => loaded('consumption', api.GET('/api/v1/reports/consumption', { params: { query: range } })),
    enabled: !!me,
    ...loading,
  })
}

export function useBalanceSheet(on: string) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'balance-sheet', me?.base_currency, on],
    queryFn: () => loaded('balance sheet', api.GET('/api/v1/reports/balance-sheet', { params: { query: { on } } })),
    enabled: !!me,
    ...loading,
  })
}
