import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { formatMoney } from '@/features/ledger/money'
import { nameOfCategory } from '@/features/ledger/names'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import { chartColor } from './chartColors'

type Schemas = components['schemas']

type Props = {
  consumption: Schemas['Consumption']
  range: { from: string; to: string }
  categories: Schemas['Category'][]
  hoveredKey?: string | null
  onHover?: (key: string | null) => void
}

/** The categories of one currency, the largest first; a parent opens into its children. */
export function CategoryBars({ consumption, range, categories, hoveredKey, onHover }: Props) {
  const { t, i18n } = useTranslation()
  const { currency } = consumption
  const positiveTotal = consumption.categories.reduce((sum, c) => sum + Math.max(0, c.total.amount_minor), 0)
  // Of every bar: a child is larger than its parent when a refund put a sibling below 0.
  const largest = Math.max(
    ...consumption.categories.flatMap((c) => [c.total, c.own, ...c.children.map((child) => child.total)]).map((m) => m.amount_minor),
  )

  /** `key` is the category whose entries the amount opens. */
  const bar = (name: string, amount: Schemas['Money'], color: string, key?: string, isTop = false) => {
    const text = formatMoney(amount, i18n.language)
    const sharePct =
      isTop && positiveTotal > 0 && amount.amount_minor > 0
        ? Math.round((amount.amount_minor / positiveTotal) * 100)
        : null
    return (
      <>
        <div className="flex items-baseline justify-between gap-3">
          <span className="flex min-w-0 items-center gap-2 font-medium wrap-anywhere">
            {isTop && (
              <span
                aria-hidden
                className="size-2.5 shrink-0 rounded-full"
                style={{ backgroundColor: color }}
              />
            )}
            <span className="min-w-0">{name}</span>
          </span>
          <span className="flex shrink-0 items-baseline gap-2 tabular-nums">
            {sharePct !== null && (
              <span className="text-xs font-normal text-muted-foreground">{sharePct}%</span>
            )}
            <span className="font-semibold">
              {key ? <Link to={`/entries?${new URLSearchParams({ category: key, currency, ...range })}`} className="-my-2.5 inline-block py-2.5 underline">{text}</Link> : text}
            </span>
          </span>
        </div>
        {amount.amount_minor > 0 && (
          <div className="h-2 w-full overflow-hidden rounded-full bg-muted/60">
            <div
              data-bar
              className="h-full rounded-full transition-all"
              style={{ width: `${(amount.amount_minor / largest) * 100}%`, backgroundColor: color }}
            />
          </div>
        )}
      </>
    )
  }

  return (
    <ul className="flex flex-col gap-3" onMouseLeave={() => onHover?.(null)}>
      {consumption.categories.map(({ key, total, own, children }, idx) => {
        const name = nameOfCategory(t, categories, key)
        const color = chartColor(idx)
        const isHovered = hoveredKey === key
        return (
          <li
            key={key}
            onMouseEnter={() => onHover?.(key)}
            className={cn(
              'flex flex-col gap-1 rounded-lg px-2 py-1.5 transition-colors -mx-2',
              isHovered && 'bg-muted/50',
            )}
          >
            {bar(name, total, color, key, true)}
            {key === 'uncategorised' && <Link to="/entries?status=to_confirm" className="inline-flex min-h-11 items-center self-start text-sm underline">{t('entry.isToConfirm')}</Link>}
            {children.length > 0 && (
              <details>
                <summary className="text-sm text-muted-foreground">{t('reports.inside', { name })}</summary>
                <ul className="flex flex-col gap-3 pt-2 pl-3 text-sm">
                  {children.map((child) => <li key={child.key} className="flex flex-col gap-1">{bar(nameOfCategory(t, categories, child.key), child.total, color, child.key)}</li>)}
                  {own.amount_minor !== 0 && <li className="flex flex-col gap-1">{bar(t('reports.noChild'), own, color)}</li>}
                </ul>
              </details>
            )}
          </li>
        )
      })}
    </ul>
  )
}
