import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useSearchParams } from 'react-router'
import { ReportSkeleton } from '@/components/ui/skeleton'
import { Field } from '@/features/auth/Field'
import { useMe } from '@/features/auth/useMe'
import { isDate, todayIn } from '@/features/ledger/date'
import { formatMoney } from '@/features/ledger/money'
import { Notes } from '@/features/ledger/Notes'
import { BalanceTable } from '@/features/reports/BalanceTable'
import { Converted } from '@/features/reports/Converted'
import { NetWorthRatioBar } from '@/features/reports/NetWorthChart'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { useBalanceSheet } from '@/features/reports/useReports'
import { cn } from '@/lib/utils'
import type { components } from '@/lib/api/schema'

/** What the user owned and owed at the end of a day; the address keeps the day. */
function NetWorth({ me }: { me: components['schemas']['Me'] }) {
  const { t, i18n } = useTranslation()
  const [params, setParams] = useSearchParams()
  const today = todayIn(me.timezone)
  // While a year is typed, the field holds years like 0020.
  const isDay = (text: string) => isDate(text) && text >= '1900' && text <= today
  const asked = params.get('on') ?? ''
  const on = isDay(asked) ? asked : today
  const [typed, setTyped] = useState(on)
  // The field follows the address when that changes otherwise, as by a tab.
  const [shown, setShown] = useState(on)
  if (shown !== on) {
    setShown(on)
    setTyped(on)
  }
  const { data, isPending, isError } = useBalanceSheet(on)
  const hasForeign = !!data?.currencies.some((s) => s.currency !== me.base_currency)

  function change(text: string) {
    setTyped(text)
    if (isDay(text)) setParams({ on: text }, { replace: true })
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <h1 className="text-2xl font-bold tracking-tight">{t('nav.reports')}</h1>
        <div className="w-full sm:w-52">
          <Field label={t('people.date')} type="date" max={today} value={typed} onChange={(e) => change(e.target.value)} error={typed > today ? 'in_future' : undefined} />
        </div>
      </div>
      <ReportTabs />
      <Notes message={isError ? t(data ? 'errors.stale' : 'errors.unknown') : undefined} />
      {!data && !isError && isPending && <ReportSkeleton />}
      {data?.currencies.length === 0 && <p className="text-muted-foreground">{t('reports.noBalances')}</p>}
      {data && hasForeign && (
        data.converted ? (
          <Converted title={t('reports.totalInCurrency', { currency: me.base_currency })} rates={data.converted.rates.map((rate) => ({ rate, on }))}>
            {(titleId) => (
              <div className="flex flex-col gap-4">
                <NetWorthRatioBar
                  assets={data.converted!.assets.amount_minor}
                  liabilities={data.converted!.liabilities.amount_minor}
                />
                <table aria-labelledby={titleId} className="w-full text-sm">
                  <tbody>
                    <tr className="font-medium">
                      <th scope="row" className="py-2 pr-3 text-left font-medium">{t('reports.assets')}</th>
                      <td className="py-2 text-right whitespace-nowrap tabular-nums">{formatMoney(data.converted!.assets, i18n.language)}</td>
                    </tr>
                    <tr className="border-t font-medium">
                      <th scope="row" className="py-2 pr-3 text-left font-medium">{t('reports.debts')}</th>
                      <td className="py-2 text-right whitespace-nowrap tabular-nums">{formatMoney(data.converted!.liabilities, i18n.language)}</td>
                    </tr>
                    <tr className={cn('border-t font-medium', data.converted!.net_worth.amount_minor < 0 ? 'bg-negative-soft/60' : 'bg-primary-soft/30')}>
                      <th scope="row" className="py-2 pr-3 text-left text-base font-semibold">{t('reports.netWorth')}</th>
                      <td className={cn('py-2 text-right text-2xl font-bold tracking-tight whitespace-nowrap tabular-nums', data.converted!.net_worth.amount_minor < 0 && 'text-destructive')}>{formatMoney(data.converted!.net_worth, i18n.language)}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            )}
          </Converted>
        ) : (
          <Converted title={t('reports.totalInCurrency', { currency: me.base_currency })} rates={null} />
        )
      )}
      {data?.currencies.map((sheet) => <BalanceTable key={sheet.currency} sheet={sheet} on={on} />)}
    </div>
  )
}

export default function NetWorthPage() {
  const { data: me } = useMe()
  return me ? <NetWorth me={me} /> : null
}
