import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useParams } from 'react-router'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { useMe } from '@/features/auth/useMe'
import { ArchiveButton } from '@/features/ledger/ArchiveButton'
import { todayIn } from '@/features/ledger/date'
import { EntryList } from '@/features/ledger/EntryList'
import { MoneyField } from '@/features/ledger/MoneyField'
import { parseAmount } from '@/features/ledger/money'
import { NameForm } from '@/features/ledger/NameForm'
import { Notes } from '@/features/ledger/Notes'
import { PersonBalances } from '@/features/ledger/PersonBalances'
import { useCreateEntry, useLedgerForm, usePatchPerson, usePeople } from '@/features/ledger/useLedger'
import { currencies } from '@/i18n/options'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import NotFoundPage from './NotFoundPage'

type Direction = components['schemas']['Direction']

/** Adds what one of the two already owed before the user began recording. */
function OpeningDebtForm({ personId, me }: { personId: string; me: components['schemas']['Me'] }) {
  const { t } = useTranslation()
  const [direction, setDirection] = useState<Direction>('owed_to_me')
  const [currency, setCurrency] = useState(me.base_currency)
  const [amount, setAmount] = useState('')
  const [date, setDate] = useState(() => todayIn(me.timezone))
  const [saved, setSaved] = useState(false)
  const { create } = useCreateEntry()
  const { save, invalid, busy, fields, message } = useLedgerForm(['direction', 'currency', 'amount', 'occurred_on'])

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setSaved(false)
    const amount_minor = parseAmount(amount, currency)
    if (amount_minor === null) return invalid('amount')
    const body = { type: 'opening_balance' as const, counterparty_id: personId, direction, amount: { amount_minor, currency }, occurred_on: date }
    if (!(await save(() => create(body)))) return
    setAmount((now) => (now === amount ? '' : now)) // keeps what was typed meanwhile
    setSaved(true)
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <h2 className="font-medium">{t('accounts.openingBalance')}</h2>
      <SelectField label={t('people.direction')} value={direction} onChange={(e) => setDirection(e.target.value as Direction)} options={[{ value: 'owed_to_me', label: t('people.theyOweMe') }, { value: 'owed_by_me', label: t('people.iOweThem') }]} error={fields.direction} />
      <SelectField label={t('accounts.currency')} value={currency} onChange={(e) => setCurrency(e.target.value)} options={currencies.map((c) => ({ value: c, label: c }))} error={fields.currency} />
      <MoneyField label={t('people.amount')} currency={currency} value={amount} onChange={setAmount} error={fields.amount} />
      <Field label={t('people.date')} type="date" required value={date} onChange={(e) => setDate(e.target.value)} hint={t('people.openingHint')} error={fields.occurred_on} />
      <Notes message={message} notice={saved ? t('settings.saved') : undefined} />
      <Button type="submit" disabled={busy}>{t('people.addOpening')}</Button>
    </form>
  )
}

export default function PersonPage() {
  const { t } = useTranslation()
  const { id = '' } = useParams()
  const { data: me } = useMe()
  const { data: people, isPending, isError } = usePeople()
  const patch = usePatchPerson(id)
  if (!me || isPending) return null
  if (isError && !people) return <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
  const person = people?.find((p) => p.id === id)
  if (!person) return <NotFoundPage />

  return (
    <>
      {isError && <p role="alert" className="mx-auto mb-4 w-full max-w-sm text-sm text-destructive">{t('errors.stale')}</p>}
      <Card key={person.id} className="mx-auto w-full max-w-sm">
        <CardHeader>
          <h1 className="text-lg font-medium wrap-anywhere">{person.name}</h1>
          {person.archived && <p className="text-muted-foreground">{t('accounts.archived')}</p>}
          <p className="flex flex-col text-base">
            <PersonBalances balances={person.balances} />
          </p>
        </CardHeader>
        <CardContent className="flex flex-col gap-8">
          {!person.archived && (
            <div className="flex flex-wrap gap-2">
              {['collect', 'repay', 'forgiven'].map((type) => (
                <Link key={type} to={`/entries/new?type=${type}&counterparty_id=${person.id}`} className={cn(buttonVariants({ variant: 'outline' }))}>
                  {t(`entry.types.${type}`)}
                </Link>
              ))}
            </div>
          )}
          {!person.archived && <OpeningDebtForm personId={person.id} me={me} />}
          <NameForm name={person.name} patch={patch} label={t('people.name')} />
          <ArchiveButton archived={person.archived} patch={patch} context="person" />
        </CardContent>
      </Card>
      <section className="mx-auto mt-6 w-full max-w-sm">
        <h2 className="font-medium">{t('entry.list')}</h2>
        <EntryList filter={{ counterparty_id: person.id }} quiet={isError} />
      </section>
    </>
  )
}
