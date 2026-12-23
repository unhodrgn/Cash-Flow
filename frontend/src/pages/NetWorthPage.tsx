import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useSearchParams } from 'react-router'
import { Field } from '@/features/auth/Field'
import { useMe } from '@/features/auth/useMe'
import { todayIn } from '@/features/ledger/date'
import { Notes } from '@/features/ledger/Notes'
import { BalanceTable } from '@/features/reports/BalanceTable'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { useBalanceSheet } from '@/features/reports/useReports'
import type { components } from '@/lib/api/schema'

/** What the user owned and owed at the end of a day; the address keeps the day. */
function NetWorth({ me }: { me: components['schemas']['Me'] }) {
  const { t } = useTranslation()
  const [params, setParams] = useSearchParams()
  const today = todayIn(me.timezone)
  // While a year is typed, the field holds years like 0020.
  const isDay = (text: string) => /^(19|2\d)\d\d-\d\d-\d\d$/.test(text) && !isNaN(Date.parse(text)) && text <= today
  const asked = params.get('on') ?? ''
  const on = isDay(asked) ? asked : today
  const [typed, setTyped] = useState(on)
  // The field follows the address when that changes otherwise, as by a tab.
  const [shown, setShown] = useState(on)
  if (shown !== on) {
    setShown(on)
    setTyped(on)
  }
  const { data, isError } = useBalanceSheet(on)

  function change(text: string) {
    setTyped(text)
    if (isDay(text)) setParams({ on: text }, { replace: true })
  }

  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <h1 className="text-xl font-semibold">{t('nav.reports')}</h1>
      <ReportTabs />
      <Field label={t('people.date')} type="date" max={today} value={typed} onChange={(e) => change(e.target.value)} error={typed > today ? 'in_future' : undefined} />
      <Notes message={isError ? t(data ? 'errors.stale' : 'errors.unknown') : undefined} />
      {data?.length === 0 && <p className="text-muted-foreground">{t('reports.noBalances')}</p>}
      {data?.map((sheet) => <BalanceTable key={sheet.currency} sheet={sheet} on={on} />)}
    </div>
  )
}

export default function NetWorthPage() {
  const { data: me } = useMe()
  return me ? <NetWorth me={me} /> : null
}
