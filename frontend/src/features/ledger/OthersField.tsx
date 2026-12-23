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

const blank = { person: '', amount: '' }
const orBlank = (others: Others) => (others.length > 0 ? others : [blank])

/** Each friend's part of a bill or its refund. The user's own part is the rest. */
export function OthersField({ value, onChange, people, currency, myPart, error }: Props) {
  const { t, i18n } = useTranslation()
  const errorId = useId()
  const rows = orBlank(value)
  const change = (i: number, part: Partial<Others[number]>) => onChange((now) => orBlank(now).map((row, j) => (i === j ? { ...row, ...part } : row)))

  return (
    <fieldset aria-describedby={error ? errorId : undefined} className="flex flex-col gap-4 rounded-lg border p-3">
      <legend className="px-1 text-sm font-medium">{t('entry.friends')}</legend>
      {rows.map((row, i) => (
        <div key={i} className="flex flex-col gap-4 border-b pb-4">
          <PersonField label={t('entry.friend', { n: i + 1 })} value={row.person} onChange={(person) => change(i, { person })} people={people} />
          <MoneyField label={t('entry.friendPart', { n: i + 1 })} currency={currency} value={row.amount} onChange={(amount) => change(i, { amount })} />
          {rows.length > 1 && (
            <Button variant="ghost" size="sm" className="self-start" onClick={() => onChange((now) => now.filter((_, j) => i !== j))}>
              <X aria-hidden />
              {t('entry.removeFriend', { n: i + 1 })}
            </Button>
          )}
        </div>
      ))}
      <Button variant="outline" onClick={() => onChange((now) => [...orBlank(now), blank])}>{t('entry.addFriend')}</Button>
      {myPart !== null && <p className="text-sm tabular-nums">{t('entry.myPart', { amount: formatMoney({ amount_minor: myPart, currency }, i18n.language) })}</p>}
      {error && <p id={errorId} className="text-sm text-destructive">{t(`fieldErrors.${error}`, { defaultValue: t('fieldErrors.invalid') })}</p>}
    </fieldset>
  )
}
