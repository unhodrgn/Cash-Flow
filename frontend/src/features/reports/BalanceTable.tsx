import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { formatDate } from '@/features/ledger/date'
import { formatMoney } from '@/features/ledger/money'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import { NetWorthChart } from './NetWorthChart'

type Schemas = components['schemas']
type Group = Schemas['Group']

const debts: Group[] = ['cards', 'loans', 'payables']
const people: Group[] = ['receivables', 'payables']

/** What the user owned and owed in one currency at the end of the day `on` (spec §8.5). */
export function BalanceTable({ sheet, on }: { sheet: Schemas['BalanceSheet']; on: string }) {
  const { t, i18n } = useTranslation()
  const id = useId()
  const row = (
    name: string,
    amount: Schemas['Money'],
    { to, strong, rowClass = '' }: { to?: string; strong?: boolean; rowClass?: string } = {},
  ) => (
    <tr key={to ?? name} className={cn('border-t hover:bg-muted/40', !to && 'font-medium', rowClass)}>
      <th
        scope="row"
        className={cn(
          'py-2 pr-3 text-left wrap-anywhere',
          to ? 'pl-3 font-normal' : 'font-medium',
          strong && 'text-base',
        )}
      >
        {to ? <Link to={to} className="-my-2 block py-2 underline">{name}</Link> : name}
      </th>
      <td
        className={cn(
          'py-2 text-right whitespace-nowrap tabular-nums',
          strong && 'text-base',
          strong && amount.amount_minor < 0 && 'text-destructive',
        )}
      >
        {formatMoney(amount, i18n.language)}
      </td>
    </tr>
  )
  const side = (isDebt: boolean) =>
    sheet.groups
      .filter(({ group }) => debts.includes(group) === isDebt)
      .flatMap(({ group, total, lines }) => [
        row(t(`reports.groups.${group}`), total),
        ...lines.map((line) =>
          row(line.name, line.amount, { to: `/${people.includes(group) ? 'people' : 'accounts'}/${line.id}` }),
        ),
      ])
  const netWorthRowClass =
    sheet.net_worth.amount_minor < 0 ? 'bg-negative-soft/60' : 'bg-primary-soft/30'

  return (
    <Card>
      <CardHeader className="pb-2">
        <h2 id={id} className="text-lg font-semibold">
          {sheet.currency} · {formatDate(on, i18n.language)}
        </h2>
      </CardHeader>
      <CardContent>
        <NetWorthChart sheet={sheet} />
        <table aria-labelledby={id} className="w-full text-sm">
          <tbody>
            {side(false)}
            {row(t('reports.assets'), sheet.assets, { strong: true, rowClass: 'bg-muted/30' })}
          </tbody>
          <tbody>
            {side(true)}
            {row(t('reports.debts'), sheet.liabilities, { strong: true, rowClass: 'bg-muted/30' })}
          </tbody>
          <tbody>{row(t('reports.netWorth'), sheet.net_worth, { strong: true, rowClass: netWorthRowClass })}</tbody>
        </table>
      </CardContent>
    </Card>
  )
}
