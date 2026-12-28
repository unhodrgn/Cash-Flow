import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { formatMoney } from '@/features/ledger/money'
import { nameOfCategory } from '@/features/ledger/names'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']

type Props = {
  consumption: Schemas['Consumption']
  range: { from: string; to: string }
  categories: Schemas['Category'][]
}

/** The categories of one currency, the largest first; a parent opens into its children. */
export function CategoryBars({ consumption, range, categories }: Props) {
  const { t, i18n } = useTranslation()
  const { currency } = consumption
  // Of every bar: a child is larger than its parent when a refund put a sibling below 0.
  const largest = Math.max(...consumption.categories.flatMap((c) => [c.total, c.own, ...c.children.map((child) => child.total)]).map((m) => m.amount_minor))

  /** `key` is the category whose entries the amount opens. */
  const bar = (name: string, amount: Schemas['Money'], key?: string) => {
    const text = formatMoney(amount, i18n.language)
    return (
      <>
        <div className="flex items-baseline justify-between gap-3">
          <span className="font-medium wrap-anywhere">{name}</span>
          <span className="shrink-0 font-semibold tabular-nums">
            {key ? <Link to={`/entries?${new URLSearchParams({ category: key, currency, ...range })}`} className="-my-2.5 inline-block py-2.5 underline">{text}</Link> : text}
          </span>
        </div>
        {amount.amount_minor > 0 && <div data-bar className="h-2 rounded-full bg-primary-text" style={{ width: `${(amount.amount_minor / largest) * 100}%` }} />}
      </>
    )
  }

  return (
    <ul className="flex flex-col gap-4">
      {consumption.categories.map(({ key, total, own, children }) => {
        const name = nameOfCategory(t, categories, key)
        return (
          <li key={key} className="flex flex-col gap-1">
            {bar(name, total, key)}
            {key === 'uncategorised' && <Link to="/entries?status=to_confirm" className="inline-flex min-h-11 items-center self-start text-sm underline">{t('entry.isToConfirm')}</Link>}
            {children.length > 0 && (
              <details>
                <summary className="text-sm text-muted-foreground">{t('reports.inside', { name })}</summary>
                <ul className="flex flex-col gap-3 pt-2 pl-3 text-sm">
                  {children.map((child) => <li key={child.key} className="flex flex-col gap-1">{bar(nameOfCategory(t, categories, child.key), child.total, child.key)}</li>)}
                  {own.amount_minor !== 0 && <li className="flex flex-col gap-1">{bar(t('reports.noChild'), own)}</li>}
                </ul>
              </details>
            )}
          </li>
        )
      })}
    </ul>
  )
}
