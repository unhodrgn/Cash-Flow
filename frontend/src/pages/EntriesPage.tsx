import { useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useSearchParams } from 'react-router'
import { buttonVariants } from '@/components/ui/button'
import { formatDate } from '@/features/ledger/date'
import { EntryList } from '@/features/ledger/EntryList'
import { categoryName } from '@/features/ledger/names'
import { useCategories, type EntryFilter } from '@/features/ledger/useLedger'
import { isCashRow } from '@/features/reports/cashRows'
import { cn } from '@/lib/utils'

/** The figure of a report whose entries the address asks for. */
function figureOf(params: URLSearchParams) {
  const { cash_row, category, currency, from = '', to = '' }: Record<string, string | undefined> = Object.fromEntries(params)
  const row = isCashRow(cash_row) ? cash_row : undefined
  if ((!row && !category) || !currency || isNaN(Date.parse(from)) || isNaN(Date.parse(to))) return undefined
  return { cash_row: row, category, currency, from, to }
}

/** All entries, those to confirm or those behind a figure; the address keeps which. */
export default function EntriesPage() {
  const { t, i18n } = useTranslation()
  const [params] = useSearchParams()
  const { data: categories = [] } = useCategories()
  const heading = useRef<HTMLHeadingElement>(null)
  const figure = figureOf(params)
  const status = !figure && params.get('status') === 'to_confirm' ? 'to_confirm' : undefined
  const filter: EntryFilter | undefined = figure ?? (status && { status })
  const category = categories.find((c) => c.key === figure?.category)
  const title = figure && [
    figure.cash_row && t(`reports.rows.${figure.cash_row}`),
    category && categoryName(t, categories, category),
    figure.currency,
    `${formatDate(figure.from, i18n.language)} – ${formatDate(figure.to, i18n.language)}`,
  ].filter((part) => part).join(' · ')
  const tab = (to: string, label: string, current: boolean) => (
    <Link to={to} aria-current={current ? 'page' : undefined} className={cn(buttonVariants({ variant: current ? 'default' : 'outline' }))}>{label}</Link>
  )
  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <h1 ref={heading} tabIndex={-1} className="text-xl font-semibold wrap-anywhere">{title ?? t('entry.list')}</h1>
      {figure ? (
        <Link to="/entries" className="underline">{t('entry.allEntries')}</Link>
      ) : (
        <div className="flex gap-2">
          {tab('/entries', t('entry.all'), !status)}
          {tab('/entries?status=to_confirm', t('entry.isToConfirm'), !!status)}
        </div>
      )}
      <EntryList key={params.toString()} filter={filter} onFocusLost={() => heading.current?.focus({ preventScroll: true })} />
    </div>
  )
}
