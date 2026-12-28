import { useTranslation } from 'react-i18next'
import { useMe } from '@/features/auth/useMe'
import { formatRange, todayIn } from '@/features/ledger/date'
import { formatMoney } from '@/features/ledger/money'
import { Notes } from '@/features/ledger/Notes'
import { useCategories } from '@/features/ledger/useLedger'
import { CategoryBars } from '@/features/reports/CategoryBars'
import { Converted } from '@/features/reports/Converted'
import { MonthPicker } from '@/features/reports/MonthPicker'
import { previousRange, rangeOf } from '@/features/reports/months'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { useConsumption, useMonth } from '@/features/reports/useReports'
import type { components } from '@/lib/api/schema'

/** The spending of a month by category, beside that of the month before. */
function Spending({ me }: { me: components['schemas']['Me'] }) {
  const { t, i18n } = useTranslation()
  const today = todayIn(me.timezone)
  const picker = useMonth(today)
  const range = rangeOf(picker.month)
  const shownTo = range.to < today ? range.to : today
  const before = previousRange(picker.month, today)
  const spent = useConsumption(range)
  const compared = useConsumption(before)
  const { data: categories, isError } = useCategories()
  const data = categories && spent.data?.currencies

  function message() {
    if (!data) return spent.isError || isError ? t('errors.unknown') : undefined
    if (spent.isError || isError || (compared.isError && compared.data)) return t('errors.stale')
    return compared.isError ? t('reports.noComparison') : undefined
  }
  const total = ({ from, to }: typeof range, amount_minor: number, currency: string, figure = 'font-medium') => (
    <>
      <span className="text-sm text-muted-foreground">{formatRange(from, to, i18n.language)}</span>
      <span className="sr-only">: </span>
      <span className={figure}>{formatMoney({ amount_minor, currency }, i18n.language)}</span>
    </>
  )
  const now = 'flex flex-col'
  const then = 'flex flex-wrap items-baseline gap-x-2 text-sm text-muted-foreground'

  const base = me.base_currency
  const spentHasForeign = !!data?.some((c) => c.currency !== base)
  const comparedData = compared.data
  const comparedHasForeign = !!comparedData?.currencies.some((c) => c.currency !== base)
  const currentTotal = !data
    ? null
    : spent.data?.converted?.total ?? (!spentHasForeign ? { amount_minor: data[0]?.total.amount_minor ?? 0, currency: base } : null)
  const comparedTotal = !comparedData
    ? null
    : comparedData.converted?.total ?? (!comparedHasForeign ? { amount_minor: comparedData.currencies[0]?.total.amount_minor ?? 0, currency: base } : null)
  const rateNotes = [
    ...(spent.data?.converted?.rates.map((rate) => ({ rate, on: shownTo })) ?? []),
    ...(comparedData?.converted?.rates.map((rate) => ({ rate, on: before.to })) ?? []),
  ]

  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <h1 className="text-2xl font-bold tracking-tight">{t('nav.reports')}</h1>
      <ReportTabs />
      <MonthPicker {...picker} />
      <Notes message={message()} />
      {data?.length === 0 && <p className="text-muted-foreground">{t('reports.noSpending')}</p>}
      {data && data.length > 0 && (spentHasForeign || comparedHasForeign) && (
        currentTotal && (spent.data?.converted || comparedData?.converted) ? (
          <Converted title={t('reports.totalInCurrency', { currency: base })} rates={rateNotes}>
            <div className="flex flex-col gap-1 tabular-nums">
              <p className={now}>{total({ from: range.from, to: shownTo }, currentTotal.amount_minor, currentTotal.currency, 'text-3xl font-bold tracking-tight')}</p>
              {comparedTotal && <p className={then}>{total(before, comparedTotal.amount_minor, comparedTotal.currency)}</p>}
            </div>
          </Converted>
        ) : (
          <Converted title={t('reports.totalInCurrency', { currency: base })} rates={null} />
        )
      )}
      {data?.map((c) => (
        <section key={c.currency} className="flex flex-col gap-3">
          <h2 className="text-lg font-semibold">{c.currency}</h2>
          <div className="flex flex-col gap-1 tabular-nums">
            <p className={now}>{total({ from: range.from, to: shownTo }, c.total.amount_minor, c.currency, 'text-2xl font-bold tracking-tight')}</p>
            {compared.data && <p className={then}>{total(before, compared.data.currencies.find((b) => b.currency === c.currency)?.total.amount_minor ?? 0, c.currency)}</p>}
          </div>
          <CategoryBars consumption={c} range={range} categories={categories!} />
        </section>
      ))}
      {!!data?.length && <p className="text-sm text-muted-foreground">{t('reports.spendingNote')}</p>}
    </div>
  )
}

export default function SpendingPage() {
  const { data: me } = useMe()
  return me ? <Spending me={me} /> : null
}
