import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { accountKinds, cashKinds, currencies, debtKinds } from '@/i18n/options'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'
import { todayIn } from './date'
import { MoneyField } from './MoneyField'
import { parseAmount } from './money'
import { useLedgerForm } from './useLedger'

/** Adds an account. */
export function AccountForm({ me, onSaved }: { me: components['schemas']['Me']; onSaved: () => void }) {
  const { t } = useTranslation()
  const [name, setName] = useState('')
  const [kind, setKind] = useState('bank')
  const [currency, setCurrency] = useState(me.base_currency)
  const [isCash, setIsCash] = useState(true)
  const [openedOn, setOpenedOn] = useState(() => todayIn(me.timezone))
  const [opening, setOpening] = useState('0')
  const { save, invalid, busy, fields, message } = useLedgerForm(['name', 'kind', 'currency', 'opened_on', 'opening_balance'])
  const cashKind = cashKinds.includes(kind)

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    const amount_minor = parseAmount(opening, currency)
    if (amount_minor === null) return invalid('opening_balance')
    const body = { name, kind, currency, is_cash: cashKind && isCash, opened_on: openedOn, opening_balance: { amount_minor, currency } }
    if (await save(() => api.POST('/api/v1/accounts', { body }))) onSaved()
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <Field label={t('accounts.name')} autoComplete="off" required maxLength={50} value={name} onChange={(e) => setName(e.target.value)} error={fields.name} />
      <SelectField label={t('accounts.kind')} value={kind} onChange={(e) => setKind(e.target.value)} options={accountKinds.map((k) => ({ value: k, label: t(`kinds.${k}`) }))} error={fields.kind} />
      <SelectField label={t('accounts.currency')} value={currency} onChange={(e) => setCurrency(e.target.value)} options={currencies.map((c) => ({ value: c, label: c }))} error={fields.currency} />
      {cashKind && (
        <label className="flex min-h-11 items-center gap-2 text-sm font-medium">
          <input type="checkbox" className="size-4 accent-primary-text" checked={isCash} onChange={(e) => setIsCash(e.target.checked)} />
          {t('accounts.isCash')}
        </label>
      )}
      <Field label={t('accounts.openedOn')} type="date" required value={openedOn} onChange={(e) => setOpenedOn(e.target.value)} error={fields.opened_on} />
      <MoneyField signed label={t('accounts.openingBalance')} currency={currency} value={opening} onChange={setOpening} hint={t(debtKinds.includes(kind) ? 'accounts.openingDebtHint' : 'accounts.openingHint')} error={fields.opening_balance} />
      <p className="text-sm text-muted-foreground">{t('accounts.fixedHint')}</p>
      {message && <p role="alert" className="text-sm text-destructive">{message}</p>}
      <Button type="submit" size="lg" disabled={busy}>{t('settings.save')}</Button>
    </form>
  )
}
