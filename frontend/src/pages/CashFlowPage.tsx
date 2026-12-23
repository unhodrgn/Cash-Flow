import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { useMe } from '@/features/auth/useMe'
import { todayIn } from '@/features/ledger/date'
import { Notes } from '@/features/ledger/Notes'
import { useCategories } from '@/features/ledger/useLedger'
import { CashFlowTable, ConvertedCashFlowTable } from '@/features/reports/CashFlowTable'
import { Converted } from '@/features/reports/Converted'
import { MonthPicker } from '@/features/reports/MonthPicker'
import { addMonths } from '@/features/reports/months'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { useCashFlow, useMonth } from '@/features/reports/useReports'
import type { components } from '@/lib/api/schema'

/** Six months of cash flow; the address keeps the last one. */
function CashFlow({ me }: { me: components['schemas']['Me'] }) {
  const { t } = useTranslation()
  const today = todayIn(me.timezone)
  const picker = useMonth(today)
  const { month, current } = picker
  const months = [-5, -4, -3, -2, -1, 0].map((n) => addMonths(month, n))
  const flows = useCashFlow(months)
  const { data: categories, isError } = useCategories()
  const data = categories && flows.data
  const failed = flows.isError || isError
  const currencies = data?.at(-1)?.currencies.map((flow) => flow.currency)
  const hasForeign = !!data?.some((report) => report.currencies.some((c) => c.currency !== me.base_currency))
  const hasConverted = !!data?.some((report) => report.converted !== null)
  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">{t('nav.reports')}</h1>
      <ReportTabs />
      <MonthPicker {...picker} />
      <Notes message={failed ? t(data ? 'errors.stale' : 'errors.unknown') : undefined} />
      {currencies?.length === 0 && (
        <p>{t('reports.noCash')} <Link to="/accounts" className="underline">{t('nav.accounts')}</Link></p>
      )}
      {data && hasForeign && (
        hasConverted ? (
          <Converted
            title={t('reports.totalInCurrency', { currency: me.base_currency })}
            rates={[]}
            usedRates={data.flatMap((r) => r.converted?.rates ?? [])}
            note={t('reports.convertedCashFlowNote')}
          >
            {(titleId) => (
              <ConvertedCashFlowTable
                currency={me.base_currency}
                titleId={titleId}
                months={months}
                converted={data.map((r) => r.converted ?? null)}
                today={today}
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
