import { useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useSearchParams } from 'react-router'
import { buttonVariants } from '@/components/ui/button'
import { formatRange, isDate } from '@/features/ledger/date'
import { EntryList } from '@/features/ledger/EntryList'
import { formatMoney } from '@/features/ledger/money'
import { categoryName } from '@/features/ledger/names'
import { useCategories, useToConfirm, type EntryFilter } from '@/features/ledger/useLedger'
import { useBills } from '@/features/planning/usePlanning'
import { isCashRow } from '@/features/reports/cashRows'
import { cn } from '@/lib/utils'

/** The figure of a report whose entries the address asks for. */
function figureOf(params: URLSearchParams) {
  const { cash_row, category, currency, from = '', to = '' }: Record<string, string | undefined> = Object.fromEntries(params)
  const row = isCashRow(cash_row) ? cash_row : undefined
  if ((!row && !category) || !currency || !isDate(from) || !isDate(to)) return undefined
  return { cash_row: row, category, currency, from, to }
}

/** Active bills overdue or due soon. */
function UpcomingBills() {
  const { t, i18n } = useTranslation()
  const { data } = useBills()
  const upcoming = data?.filter((b) => b.active && (b.due_state === 'overdue' || b.due_state === 'due_today' || b.due_state === 'due_soon')).slice(0, 3) ?? []
  if (upcoming.length === 0) return null
  return (
    <section aria-labelledby="upcoming-bills" className="rounded-xl bg-muted px-4 pt-1 pb-3">
      <div className="flex items-center justify-between gap-2">
        <h2 id="upcoming-bills" className="text-sm font-semibold">{t('bills.upcomingTitle')}</h2>
        <Link to="/bills" className="inline-flex min-h-11 items-center text-sm underline">{t('bills.manageAll')}</Link>
      </div>
      <ul className="text-sm">
        {upcoming.map((bill) => (
          <li key={bill.id} className="flex items-center justify-between gap-2 py-1.5">
            <span className="min-w-0 wrap-anywhere">
              {bill.name} · {t(`bills.dueStates.${bill.due_state}`)}
            </span>
            <span className="shrink-0 font-semibold tabular-nums">{formatMoney(bill.amount, i18n.language)}</span>
          </li>
        ))}
      </ul>
    </section>
  )
}

/** All entries, those to confirm or those behind a figure; the address keeps which. */
export default function EntriesPage() {
  const { t, i18n } = useTranslation()
  const [params] = useSearchParams()
  const { data: categories = [] } = useCategories()
  const { data: toConfirm } = useToConfirm()
  const heading = useRef<HTMLHeadingElement>(null)
  const figure = figureOf(params)
  const status = !figure && params.get('status') === 'to_confirm' ? 'to_confirm' : undefined
  const filter: EntryFilter | undefined = figure ?? (status && { status })
  const category = categories.find((c) => c.key === figure?.category)
  const title = figure && [
    figure.cash_row && t(`reports.rows.${figure.cash_row}`),
    category && categoryName(t, categories, category),
    figure.currency,
    formatRange(figure.from, figure.to, i18n.language),
  ].filter((part) => part).join(' · ')
  const tab = (to: string, label: string, current: boolean) => (
    <Link to={to} aria-current={current ? 'page' : undefined} className={cn(buttonVariants({ variant: current ? 'default' : 'outline', size: 'sm' }), 'rounded-full px-4')}>{label}</Link>
  )
  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <div className="flex items-center justify-between gap-2">
        <h1 ref={heading} tabIndex={-1} className="text-2xl font-bold tracking-tight wrap-anywhere">{title ?? t('entry.list')}</h1>
        {!figure && <Link to="/entries/new" className={buttonVariants({ size: 'sm' })}>{t('entry.title')}</Link>}
      </div>
      {figure ? (
        <Link to="/entries" className="inline-flex min-h-11 items-center self-start underline">{t('entry.allEntries')}</Link>
      ) : (
        <>
          <UpcomingBills />
          <div className="flex gap-2">
            {tab('/entries', t('entry.all'), !status)}
            {tab('/entries?status=to_confirm', [t('entry.isToConfirm'), toConfirm?.count].filter(Boolean).join(' · '), !!status)}
          </div>
          {status && !!toConfirm?.count && <p className="font-medium tabular-nums">{toConfirm.amounts.map((m) => formatMoney(m, i18n.language)).join(' · ')}</p>}
        </>
      )}
      <EntryList key={params.toString()} filter={filter} onFocusLost={() => heading.current?.focus({ preventScroll: true })} />
    </div>
  )
}
