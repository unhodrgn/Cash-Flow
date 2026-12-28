import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { todayIn } from '@/features/ledger/date'
import { Notes } from '@/features/ledger/Notes'
import { useLedgerForm } from '@/features/ledger/useLedger'
import { currencies } from '@/i18n/options'
import type { components } from '@/lib/api/schema'
import { formatRate, parseRate } from './rate'
import { saveOwnRate } from './useRates'

type Props = {
  me: components['schemas']['Me']
  rates?: components['schemas']['RateView'][]
}

/** Saves or replaces the user's own rate for a currency pair and date. */
export function OwnRateForm({ me, rates }: Props) {
  const { t, i18n } = useTranslation()
  const others = currencies.filter((c) => c !== me.base_currency)
  const [currency, setCurrency] = useState(others[0])
  const [rateText, setRateText] = useState('')
  const [date, setDate] = useState(() => todayIn(me.timezone))
  const { save, reject, busy, fields, message } = useLedgerForm(['date', 'from', 'to', 'rate'])

  const base = me.base_currency
  const shown = rates?.find((r) => (r.from === currency && r.to === base) || (r.from === base && r.to === currency))
  const from = shown ? shown.from : currency
  const to = shown ? shown.to : base
  const parsed = parseRate(rateText)
  const hint = parsed === null ? undefined : formatRate(parsed, i18n.language)

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    if (parsed === null) return reject({ rate: 'unclear_rate' })
    if (await save(() => saveOwnRate({ date, from, to, rate: parsed }))) setRateText('')
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <SelectField
        label={t('rates.currency')}
        value={currency}
        onChange={(e) => setCurrency(e.target.value)}
        options={others.map((c) => ({ value: c, label: c }))}
        error={fields.from ?? fields.to}
      />
      <Field
        label={t('rates.pairRate', { from, to })}
        inputMode="decimal"
        autoComplete="off"
        required
        value={rateText}
        onChange={(e) => setRateText(e.target.value)}
        hint={hint}
        error={fields.rate}
      />
      <Field label={t('rates.date')} type="date" required value={date} onChange={(e) => setDate(e.target.value)} error={fields.date} />
      <Notes message={message} />
      <Button type="submit" size="lg" disabled={busy}>{t('settings.save')}</Button>
    </form>
  )
}
