import { useId } from 'react'
import { X } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import type { components } from '@/lib/api/schema'
import type { Draft } from './eventForms'
import { MoneyField } from './MoneyField'
import { formatMoney } from './money'
import { PersonField } from './PersonField'

type Others = Draft['others']
type Props = {
  value: Others
  /** Gets a change of the latest rows: a friend may be added while more is typed. */
  onChange: (update: (others: Others) => Others) => void
  people: components['schemas']['Counterparty'][]
  currency: string
  /** What the friends leave; null while it is not known. */
  myPart: number | null
  error?: string
}

const blank = { id: 'blank', person: '', amount: '' }
let added = 0
const orBlank = (others: Others) => (others.length > 0 ? others : [blank])

/** Each friend's part of a bill or its refund. The user's own part is the rest. */
export function OthersField({ value, onChange, people, currency, myPart, error }: Props) {
  const { t, i18n } = useTranslation()
  const errorId = useId()
  const rows = orBlank(value)
  const change = (id: string, part: Partial<Others[number]>) => onChange((now) => orBlank(now).map((row) => (row.id === id ? { ...row, ...part } : row)))

  function addRow() {
    const row = { ...blank, id: `added-${++added}` }
    onChange((now) => [...orBlank(now), row])
  }

  return (
    <fieldset data-invalid={error ? true : undefined} aria-describedby={error ? errorId : undefined} className="flex flex-col gap-4 rounded-xl border p-3">
      <legend className="px-1 text-sm font-medium">{t('entry.friends')}</legend>
      {rows.map((row, i) => (
        <div key={row.id} className="flex flex-col gap-4 border-b pb-4">
          <PersonField label={t('entry.friend', { n: i + 1 })} value={row.person} onChange={(person) => change(row.id, { person })} people={people} />
          <MoneyField label={t('entry.friendPart', { n: i + 1 })} currency={currency} value={row.amount} onChange={(amount) => change(row.id, { amount })} />
          {rows.length > 1 && (
            <Button variant="ghost" size="sm" className="self-start" onClick={() => onChange((now) => now.filter(({ id }) => id !== row.id))}>
              <X aria-hidden />
              {t('entry.removeFriend', { n: i + 1 })}
            </Button>
          )}
        </div>
      ))}
      <Button variant="outline" onClick={addRow}>{t('entry.addFriend')}</Button>
      {myPart !== null && <p className="text-sm tabular-nums">{t('entry.myPart', { amount: formatMoney({ amount_minor: myPart, currency }, i18n.language) })}</p>}
      {error && <p id={errorId} className="text-sm text-destructive">{t(`fieldErrors.${error}`, { defaultValue: t('fieldErrors.invalid') })}</p>}
    </fieldset>
  )
}
