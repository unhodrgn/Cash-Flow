import { useEffect, useId, useRef, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { formatMoney } from '@/features/ledger/money'
import { nameOfCategory } from '@/features/ledger/names'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import { cashRows, isCashRow } from './cashRows'
import { monthName, rangeOf } from './months'

type Schemas = components['schemas']
type CashFlow = Schemas['CashFlow']
type CashRow = Schemas['CashRow']

type Props = {
  currency: string
  /** Oldest first. */
  months: string[]
  /** The table of each month; none if the currency is new since that month was loaded. */
  flows: (CashFlow | undefined)[]
  /** The running month. */
  current: string
  categories: Schemas['Category'][]
}

/** The cash flow in one currency with months as columns (spec §8.2). */
export function CashFlowTable({ currency, months, flows, current, categories }: Props) {
  const { t, i18n } = useTranslation()
  const id = useId()
  const box = useRef<HTMLDivElement>(null)
  const last = months.at(-1)
  // On a phone the newest month shows first.
  useEffect(() => {
    if (box.current) box.current.scrollLeft = box.current.scrollWidth
  }, [last])

  const line = (key: string, name: string, cell: (flow: CashFlow, month: string) => ReactNode, { strong = false, indent = false, highlight = false } = {}) => (
    <tr key={key} className={cn('border-t hover:bg-muted/40', strong && 'font-medium', highlight && 'bg-muted/30')}>
      <th scope="row" className={cn('sticky left-0 w-32 min-w-32 py-2 pr-2 text-left break-keep wrap-anywhere sm:w-44', highlight ? 'bg-[color-mix(in_oklch,var(--card),var(--muted)_30%)]' : 'bg-card', strong ? 'font-medium' : 'font-normal', indent && 'pl-3')}>{name}</th>
      {flows.map((flow, i) => <td key={months[i]} className="min-w-[calc((100cqw-8rem)/2)] py-2 pl-4 text-right whitespace-nowrap tabular-nums sm:min-w-0">{(flow && cell(flow, months[i])) ?? '–'}</td>)}
    </tr>
  )
  const money = (amount: Schemas['Money'], signed?: boolean) => formatMoney(amount, i18n.language, signed)

  /** The amount of a row, or of one category of it, with a link to its entries. */
  const amountLine = (row: CashRow, key?: string) =>
    line(`${row} ${key}`, key ? nameOfCategory(t, categories, key) : t(`reports.rows.${row}`), (flow, month) => {
      const found = flow.rows.find((r) => r.row === row && (!key || r.category_key === key))
      if (!found) return undefined
      const query = new URLSearchParams({ cash_row: row, ...(key && { category: key }), currency, ...rangeOf(month) })
      return <Link to={`/entries?${query}`} className="-my-2 block py-2 underline">{money(found.amount)}</Link>
    }, { indent: !!key })

  // Those of the newest month first, where they are sorted by amount.
  const rows = flows.toReversed().flatMap((flow) => flow?.rows ?? [])
  const linesOf = (way: 'in' | 'out') =>
    Object.keys(cashRows).filter(isCashRow).filter((row) => cashRows[row] === way && rows.some((r) => r.row === row)).flatMap((row) => {
      const keys = [...new Set(rows.filter((r) => r.row === row).map((r) => r.category_key))].filter((key) => key != null)
      if (keys.length === 0) return [amountLine(row)]
      const subtotal = line(row, t(`reports.rows.${row}`), (flow) => {
        const parts = flow.rows.filter((r) => r.row === row)
        return parts.length ? money({ currency, amount_minor: parts.reduce((sum, r) => sum + r.amount.amount_minor, 0) }) : undefined
      })
      return [subtotal, ...keys.map((key) => amountLine(row, key))]
    })
  const section = (name: string) => (
    <tr className="border-t">
      <th scope="rowgroup" colSpan={months.length + 1} className="pt-4 pb-1 text-left font-medium">
        <span className="sticky left-0">{name}</span>
      </th>
    </tr>
  )

  return (
    <Card>
      <CardHeader className="pb-2">
        <h2 id={id} className="text-lg font-semibold">{currency}</h2>
      </CardHeader>
      <CardContent>
        {/* It takes the focus, so that arrow keys can scroll it. */}
        <div ref={box} role="region" aria-labelledby={id} tabIndex={0} className="@container scroll-pl-36 overflow-x-auto">
          <table aria-labelledby={id} className="w-full text-sm">
            <thead>
              <tr>
                <td className="sticky left-0 bg-card" />
                {months.map((month) => (
                  <th key={month} scope="col" className="pb-2 pl-4 text-right align-bottom font-medium whitespace-nowrap">
                    {monthName(month, i18n.language)}
                    {month === current && <span className="block text-xs font-normal text-muted-foreground">{t('reports.toToday')}</span>}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {line('opening', t('reports.opening'), (f) => money(f.opening), { strong: true })}
              {flows.some((f) => f?.accounts_added.amount_minor) &&
                line('added', t('reports.accountsAdded'), (f) => (f.accounts_added.amount_minor ? money(f.accounts_added) : undefined))}
            </tbody>
            <tbody>
              {section(t('reports.moneyIn'))}
              {linesOf('in')}
              {line('inflow', t('reports.totalIn'), (f) => money(f.inflow), { strong: true })}
            </tbody>
            <tbody>
              {section(t('reports.moneyOut'))}
              {linesOf('out')}
              {line('outflow', t('reports.totalOut'), (f) => money(f.outflow), { strong: true })}
            </tbody>
            <tbody>
              {line('net', t('reports.net'), (f) => (
                <span className={cn(f.net.amount_minor > 0 ? 'text-primary-text' : f.net.amount_minor < 0 ? 'text-destructive' : '')}>
                  {money(f.net, true)}
                </span>
              ), { strong: true })}
              {line('closing', t('reports.closing'), (f) => money(f.closing), { strong: true, highlight: true })}
            </tbody>
          </table>
        </div>
      </CardContent>
    </Card>
  )
}

type ConvertedProps = {
  titleId: string
  months: string[]
  converted: (Schemas['ConvertedCashFlow'] | null)[]
  current: string
}

/** Six months of converted cash flow in the user's base currency, without links. */
export function ConvertedCashFlowTable({ titleId, months, converted, current }: ConvertedProps) {
  const { t, i18n } = useTranslation()
  const box = useRef<HTMLDivElement>(null)
  const last = months.at(-1)
  useEffect(() => {
    if (box.current) box.current.scrollLeft = box.current.scrollWidth
  }, [last])

  const money = (amount: Schemas['Money'], signed?: boolean) => formatMoney(amount, i18n.language, signed)
  const line = (key: string, name: string, cell: (c: Schemas['ConvertedCashFlow']) => ReactNode, { strong = false, highlight = false } = {}) => (
    <tr key={key} className={cn('border-t hover:bg-muted/40', strong && 'font-medium', highlight && 'bg-muted/30')}>
      <th scope="row" className={cn('sticky left-0 w-32 min-w-32 py-2 pr-2 text-left break-keep wrap-anywhere sm:w-44', highlight ? 'bg-[color-mix(in_oklch,var(--card),var(--muted)_30%)]' : 'bg-card', strong ? 'font-medium' : 'font-normal')}>{name}</th>
      {converted.map((c, i) => (
        <td key={months[i]} className="min-w-[calc((100cqw-8rem)/2)] py-2 pl-4 text-right whitespace-nowrap tabular-nums sm:min-w-0">
          {(c && cell(c)) ?? '–'}
        </td>
      ))}
    </tr>
  )

  return (
    <div ref={box} role="region" aria-labelledby={titleId} tabIndex={0} className="@container scroll-pl-36 overflow-x-auto">
      <table aria-labelledby={titleId} className="w-full text-sm">
        <thead>
          <tr>
            <td className="sticky left-0 bg-card" />
            {months.map((month) => (
              <th key={month} scope="col" className="pb-2 pl-4 text-right align-bottom font-medium whitespace-nowrap">
                {monthName(month, i18n.language)}
                {month === current && <span className="block text-xs font-normal text-muted-foreground">{t('reports.toToday')}</span>}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {line('opening', t('reports.opening'), (c) => money(c.opening), { strong: true })}
          {converted.some((c) => c?.accounts_added.amount_minor) &&
            line('added', t('reports.accountsAdded'), (c) => (c.accounts_added.amount_minor ? money(c.accounts_added) : undefined))}
          {line('inflow', t('reports.moneyIn'), (c) => money(c.inflow))}
          {line('outflow', t('reports.moneyOut'), (c) => money(c.outflow))}
          {line('net', t('reports.net'), (c) => (
            <span className={cn(c.net.amount_minor > 0 ? 'text-primary-text' : c.net.amount_minor < 0 ? 'text-destructive' : '')}>
              {money(c.net, true)}
            </span>
          ), { strong: true })}
          {line('fx_effect', t('reports.fxEffect'), (c) => money(c.fx_effect, true))}
          {line('closing', t('reports.closing'), (c) => money(c.closing), { strong: true, highlight: true })}
        </tbody>
      </table>
    </div>
  )
}
