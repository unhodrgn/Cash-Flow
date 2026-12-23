import { useQueries } from '@tanstack/react-query'
import { useMe } from '@/features/auth/useMe'
import { loaded, loading } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'
import { rangeOf } from './months'

/** The cash flow of each month. `data` only when every month is there, so a missing one never reads as 0. */
export function useCashFlow(months: string[]) {
  const { data: me } = useMe()
  const queries = useQueries({
    queries: months.map((month) => ({
      queryKey: ['ledger', me?.id, 'cash-flow', month],
      queryFn: () => loaded('cash flow', api.GET('/api/v1/reports/cash-flow', { params: { query: rangeOf(month) } })),
      enabled: !!me,
      ...loading,
    })),
  })
  const data = queries.map((q) => q.data).filter((d) => d !== undefined)
  return {
    data: data.length === months.length ? data : undefined,
    isError: queries.some((q) => q.isError),
  }
}
