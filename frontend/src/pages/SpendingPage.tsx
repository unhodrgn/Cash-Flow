import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { ReportSkeleton } from '@/components/ui/skeleton'
import { useMe } from '@/features/auth/useMe'
import { formatRange, todayIn } from '@/features/ledger/date'
import { formatMoney } from '@/features/ledger/money'
import { Notes } from '@/features/ledger/Notes'
import { useCategories } from '@/features/ledger/useLedger'
import { CategoryBars } from '@/features/reports/CategoryBars'
import { chartColor } from '@/features/reports/chartColors'
import { Converted } from '@/features/reports/Converted'
import { MonthPicker } from '@/features/reports/MonthPicker'
import { previousRange, rangeOf } from '@/features/reports/months'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { SpendingDonut } from '@/features/reports/SpendingDonut'
import { useConsumption, useMonth } from '@/features/reports/useReports'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'

type Schemas = components['schemas']

function DeltaBadge({ current, previous }: { current: number; previous: number }) {
  const { t } = useTranslation()
  if (previous <= 0 || current < 0) return null
  const pct = Math.round(((current - previous) / previous) * 100)
  if (pct === 0) return null
  const up = pct > 0
  return (
    <span
      className={cn(
        'inline-flex items-center rounded-full px-2 py-0.5 text-xs font-medium tabular-nums',
        up ? 'bg-negative-soft text-destructive' : 'bg-primary-soft text-primary-text',
      )}
    >
      {up ? '↑' : '↓'} {Math.abs(pct)}% {t('reports.vsPrevious')}
    </span>
  )
}

function CurrencySpendingCard({
  consumption,
  compared,
  range,
  shownTo,
  before,
  categories,
  totalLine,
}: {
  consumption: Schemas['Consumption']
  compared: Schemas['Consumption'] | undefined
  range: { from: string; to: string }
  shownTo: string
  before: { from: string; to: string }
  categories: Schemas['Category'][]
  totalLine: (r: { from: string; to: string }, amount_minor: number, currency: string, figure?: string) => React.ReactNode
}) {
  const [hoveredKey, setHoveredKey] = useState<string | null>(null)
  const slices = consumption.categories.map((cat, idx) => ({
    key: cat.key,
    amount: cat.total.amount_minor,
    color: chartColor(idx),
  }))
  const hasPositiveSlices = slices.some((s) => s.amount > 0)

  return (
    <Card>
      <CardHeader className="flex flex-col gap-2 pb-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-lg font-semibold">{consumption.currency}</h2>
          {compared && (
            <DeltaBadge
              current={consumption.total.amount_minor}
              previous={compared.total.amount_minor}
            />
          )}
        </div>
        <div className="flex flex-col gap-1 tabular-nums">
          <p className="flex flex-col">
            {totalLine({ from: range.from, to: shownTo }, consumption.total.amount_minor, consumption.currency, 'text-2xl font-bold tracking-tight sm:text-3xl')}
          </p>
          {compared && (
            <p className="flex flex-wrap items-baseline gap-x-2 text-sm text-muted-foreground">
              {totalLine(before, compared.total.amount_minor, consumption.currency)}
            </p>
          )}
        </div>
      </CardHeader>
      <CardContent
        className={cn(
          'grid grid-cols-1 items-start gap-6',
          hasPositiveSlices && 'md:grid-cols-[200px_1fr]',
        )}
      >
        {hasPositiveSlices && (
          <SpendingDonut
            slices={slices}
            currency={consumption.currency}
            hoveredKey={hoveredKey}
            onHover={setHoveredKey}
          />
        )}
        <CategoryBars
          consumption={consumption}
          range={range}
          categories={categories}
          hoveredKey={hoveredKey}
          onHover={setHoveredKey}
        />
      </CardContent>
    </Card>
  )
}

/** The spending of a month by category, beside that of the month before. */
function Spending({ me }: { me: Schemas['Me'] }) {
  const { t, i18n } = useTranslation()
  const today = todayIn(me.timezone)
  const picker = useMonth(today)
  const range = rangeOf(picker.month)
  const shownTo = range.to < today ? range.to : today
  const before = previousRange(picker.month, today)
  const spent = useConsumption(range)
  const compared = useConsumption(before)
  const { data: categories, isPending: categoriesPending, isError } = useCategories()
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
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-2xl font-bold tracking-tight">{t('nav.reports')}</h1>
        <MonthPicker {...picker} />
      </div>
      <ReportTabs />
      <Notes message={message()} />
      {!data && !spent.isError && !isError && (spent.isPending || categoriesPending) && <ReportSkeleton />}
      {data?.length === 0 && <p className="text-muted-foreground">{t('reports.noSpending')}</p>}
      {data && data.length > 0 && (spentHasForeign || comparedHasForeign) && (
        currentTotal && (spent.data?.converted || comparedData?.converted) ? (
          <Converted title={t('reports.totalInCurrency', { currency: base })} rates={rateNotes}>
            <div className="flex flex-col gap-1.5 tabular-nums">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className={now}>{total({ from: range.from, to: shownTo }, currentTotal.amount_minor, currentTotal.currency, 'text-3xl font-bold tracking-tight')}</p>
                {comparedTotal && (
                  <DeltaBadge current={currentTotal.amount_minor} previous={comparedTotal.amount_minor} />
                )}
              </div>
              {comparedTotal && <p className={then}>{total(before, comparedTotal.amount_minor, comparedTotal.currency)}</p>}
            </div>
          </Converted>
        ) : (
          <Converted title={t('reports.totalInCurrency', { currency: base })} rates={null} />
        )
      )}
      {data?.map((c) => {
        const comp = compared.data
          ? compared.data.currencies.find((b) => b.currency === c.currency) ?? {
              currency: c.currency,
              total: { amount_minor: 0, currency: c.currency },
              categories: [],
            }
          : undefined
        return (
          <CurrencySpendingCard
            key={c.currency}
            consumption={c}
            compared={comp}
            range={range}
            shownTo={shownTo}
            before={before}
            categories={categories!}
            totalLine={total}
          />
        )
      })}
      {!!data?.length && <p className="text-sm text-muted-foreground">{t('reports.spendingNote')}</p>}
    </div>
  )
}

export default function SpendingPage() {
  const { data: me } = useMe()
  return me ? <Spending me={me} /> : null
}
