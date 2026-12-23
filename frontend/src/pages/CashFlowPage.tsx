import { ChevronLeft, ChevronRight } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Link, useSearchParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { useMe } from '@/features/auth/useMe'
import { todayIn } from '@/features/ledger/date'
import { Notes } from '@/features/ledger/Notes'
import { useCategories } from '@/features/ledger/useLedger'
import { CashFlowTable } from '@/features/reports/CashFlowTable'
import { addMonths, monthName } from '@/features/reports/months'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { useCashFlow } from '@/features/reports/useReports'
import type { components } from '@/lib/api/schema'

/** Six months of cash flow; the address keeps the last one. */
function CashFlow({ me }: { me: components['schemas']['Me'] }) {
  const { t, i18n } = useTranslation()
  const [params, setParams] = useSearchParams()
  const current = todayIn(me.timezone).slice(0, 7)
  const asked = params.get('month') ?? ''
  const month = /^[12]\d{3}-(0[1-9]|1[0-2])$/.test(asked) && asked < current ? asked : current
  const months = [-5, -4, -3, -2, -1, 0].map((n) => addMonths(month, n))
  const flows = useCashFlow(months)
  const { data: categories, isError } = useCategories()
  const data = categories && flows.data
  const failed = flows.isError || isError
  const currencies = data?.at(-1)?.map((flow) => flow.currency)
  const go = (n: number) => setParams({ month: addMonths(month, n) })
  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">{t('nav.reports')}</h1>
      <ReportTabs />
      <div className="flex items-center gap-2">
        <Button variant="outline" size="icon" aria-label={t('reports.earlier')} onClick={() => go(-1)}><ChevronLeft aria-hidden /></Button>
        <span aria-live="polite" className="min-w-24 text-center">{monthName(month, i18n.language)}</span>
        <Button variant="outline" size="icon" aria-label={t('reports.later')} disabled={month === current} onClick={() => go(1)}><ChevronRight aria-hidden /></Button>
      </div>
      <Notes message={failed ? t(data ? 'errors.stale' : 'errors.unknown') : undefined} />
      {currencies?.length === 0 && (
        <p>{t('reports.noCash')} <Link to="/accounts" className="underline">{t('nav.accounts')}</Link></p>
      )}
      {data && currencies?.map((currency) => (
        <CashFlowTable key={currency} currency={currency} months={months} flows={data.map((flow) => flow.find((f) => f.currency === currency))} current={current} categories={categories} />
      ))}
      {!!currencies?.length && <p className="text-sm text-muted-foreground">{t('reports.cashFlowNote')}</p>}
    </div>
  )
}

export default function CashFlowPage() {
  const { data: me } = useMe()
  return me ? <CashFlow me={me} /> : null
}
