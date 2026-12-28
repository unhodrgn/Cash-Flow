import { ArrowDownLeft, ArrowUpRight, Scale, Wallet } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { ReportSkeleton } from '@/components/ui/skeleton'
import { useMe } from '@/features/auth/useMe'
import { todayIn } from '@/features/ledger/date'
import { formatMoney } from '@/features/ledger/money'
import { Notes } from '@/features/ledger/Notes'
import { useCategories } from '@/features/ledger/useLedger'
import { CashFlowChart } from '@/features/reports/CashFlowChart'
import { CashFlowTable, ConvertedCashFlowTable } from '@/features/reports/CashFlowTable'
import { Converted } from '@/features/reports/Converted'
import { KpiCard } from '@/features/reports/KpiCard'
import { MonthPicker } from '@/features/reports/MonthPicker'
import { addMonths, rangeOf } from '@/features/reports/months'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { useCashFlow, useMonth } from '@/features/reports/useReports'
import type { components } from '@/lib/api/schema'

/** Six months of cash flow; the address keeps the last one. */
function CashFlow({ me }: { me: components['schemas']['Me'] }) {
  const { t, i18n } = useTranslation()
  const today = todayIn(me.timezone)
  const picker = useMonth(today)
  const { month, current } = picker
  const months = [-5, -4, -3, -2, -1, 0].map((n) => addMonths(month, n))
  const flows = useCashFlow(months)
  const { data: categories, isPending: categoriesPending, isError } = useCategories()
  const data = categories && flows.data
  const failed = flows.isError || isError
  const currencies = data?.at(-1)?.currencies.map((flow) => flow.currency)
  const hasForeign = !!data?.some((report) => report.currencies.some((c) => c.currency !== me.base_currency))
  const hasConverted = !!data?.some((report) => report.converted !== null)
  // The newest first, each with the day it stands for: the end of its month, or today.
  const rates = (data ?? []).map((report, i) => {
    const { to } = rangeOf(months[i])
    return (report.converted?.rates ?? []).map((rate) => ({ rate, on: to < today ? to : today }))
  }).toReversed().flat()

  const showOverview = !hasForeign || hasConverted
  const primaryCurrency = showOverview
    ? hasForeign
      ? me.base_currency
      : currencies?.[0]
    : undefined
  const overviewPoints =
    data && primaryCurrency
      ? data.map((report) => {
          const entry = hasForeign
            ? report.converted
            : report.currencies.find((f) => f.currency === primaryCurrency)
          return entry
            ? {
                inflow: entry.inflow.amount_minor,
                outflow: entry.outflow.amount_minor,
                net: entry.net.amount_minor,
                closing: entry.closing.amount_minor,
              }
            : null
        })
      : []
  const latestPoint = overviewPoints.at(-1)
  const hasOverviewPoints = overviewPoints.some(Boolean)
  const fmt = (amount_minor: number, signed = false) =>
    formatMoney({ amount_minor, currency: primaryCurrency! }, i18n.language, signed)

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-2xl font-bold tracking-tight">{t('nav.reports')}</h1>
        <MonthPicker {...picker} />
      </div>
      <ReportTabs />
      <Notes message={failed ? t(data ? 'errors.stale' : 'errors.unknown') : undefined} />
      {!data && !failed && (flows.isPending || categoriesPending) && <ReportSkeleton />}
      {currencies?.length === 0 && (
        <p>{t('reports.noCash')} <Link to="/accounts" className="underline">{t('nav.accounts')}</Link></p>
      )}
      {data && primaryCurrency && latestPoint && (
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <KpiCard
            label={t('reports.totalIn')}
            value={fmt(latestPoint.inflow)}
            icon={<ArrowDownLeft aria-hidden className="size-4 text-primary-text" />}
            tone="positive"
          />
          <KpiCard
            label={t('reports.totalOut')}
            value={fmt(latestPoint.outflow)}
            icon={<ArrowUpRight aria-hidden className="size-4 text-destructive" />}
          />
          <KpiCard
            label={t('reports.net')}
            value={fmt(latestPoint.net, true)}
            icon={<Scale aria-hidden className="size-4" />}
            tone={latestPoint.net > 0 ? 'positive' : latestPoint.net < 0 ? 'negative' : 'neutral'}
          />
          <KpiCard
            label={t('reports.closing')}
            value={fmt(latestPoint.closing)}
            icon={<Wallet aria-hidden className="size-4" />}
            tone={latestPoint.closing < 0 ? 'negative' : 'neutral'}
          />
        </div>
      )}
      {data && primaryCurrency && hasOverviewPoints && (
        <CashFlowChart currency={primaryCurrency} months={months} points={overviewPoints} />
      )}
      {data && hasForeign && (
        hasConverted ? (
          <Converted
            title={t('reports.totalInCurrency', { currency: me.base_currency })}
            rates={rates}
            note={t('reports.convertedCashFlowNote')}
          >
            {(titleId) => (
              <ConvertedCashFlowTable
                titleId={titleId}
                months={months}
                converted={data.map((r) => r.converted ?? null)}
                current={current}
              />
            )}
          </Converted>
        ) : (
          <Converted title={t('reports.totalInCurrency', { currency: me.base_currency })} rates={null} />
        )
      )}
      {data && currencies?.map((currency) => (
        <CashFlowTable key={currency} currency={currency} months={months} flows={data.map((report) => report.currencies.find((f) => f.currency === currency))} current={current} categories={categories} />
      ))}
      {!!currencies?.length && <p className="text-sm text-muted-foreground">{t('reports.cashFlowNote')}</p>}
    </div>
  )
}

export default function CashFlowPage() {
  const { data: me } = useMe()
  return me ? <CashFlow me={me} /> : null
}
