import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useParams } from 'react-router'
import { BackLink } from '@/components/ui/back-link'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { DetailSkeleton } from '@/components/ui/skeleton'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { useMe } from '@/features/auth/useMe'
import { ArchiveButton } from '@/features/ledger/ArchiveButton'
import { formatDate, todayIn } from '@/features/ledger/date'
import { EntryList } from '@/features/ledger/EntryList'
import { MoneyField } from '@/features/ledger/MoneyField'
import { parseAmount } from '@/features/ledger/money'
import { NameForm } from '@/features/ledger/NameForm'
import { Notes } from '@/features/ledger/Notes'
import { PersonBalances } from '@/features/ledger/PersonBalances'
import { useCreateEntry, useLedgerForm, usePatchPerson, usePeople, useRefreshLedger } from '@/features/ledger/useLedger'
import { createCounterpartyLinkInvite, deleteCounterpartyLink } from '@/features/splits/useSplits'
import { errorKey } from '@/lib/api/errors'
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
      <h2 className="text-lg font-semibold">{t('accounts.openingBalance')}</h2>
      <SelectField label={t('people.direction')} value={direction} onChange={(e) => setDirection(e.target.value as Direction)} options={[{ value: 'owed_to_me', label: t('people.theyOweMe') }, { value: 'owed_by_me', label: t('people.iOweThem') }]} error={fields.direction} />
      <SelectField label={t('accounts.currency')} value={currency} onChange={(e) => setCurrency(e.target.value)} options={currencies.map((c) => ({ value: c, label: c }))} error={fields.currency} />
      <MoneyField label={t('people.amount')} currency={currency} value={amount} onChange={setAmount} error={fields.amount} />
      <Field label={t('people.date')} type="date" required value={date} onChange={(e) => setDate(e.target.value)} hint={t('people.openingHint')} error={fields.occurred_on} />
      <Notes message={message} notice={saved ? t('settings.saved') : undefined} />
      <Button type="submit" size="lg" disabled={busy}>{t('people.addOpening')}</Button>
    </form>
  )
}

function LinkAccountSection({ person }: { person: components['schemas']['Counterparty'] }) {
  const { t, i18n } = useTranslation()
  const refresh = useRefreshLedger()
  const [invite, setInvite] = useState<{ url: string; expiresAt: string }>()
  const [copied, setCopied] = useState(false)
  const [confirmingUnlink, setConfirmingUnlink] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()

  if (person.archived && !person.linked_display_name) return null

  async function createInvite() {
    setBusy(true)
    setError(undefined)
    setCopied(false)
    try {
      const { data, error: err } = await createCounterpartyLinkInvite(person.id)
      if (!data) {
        setError(t(errorKey(err)))
        return
      }
      const url = `${window.location.origin}/people/link?code=${encodeURIComponent(data.code)}`
      setInvite({ url, expiresAt: data.expires_at })
    } catch {
      setError(t('errors.unknown'))
    } finally {
      setBusy(false)
    }
  }

  async function copyLink() {
    if (!invite) return
    try {
      await navigator.clipboard.writeText(invite.url)
      setCopied(true)
    } catch {
      setCopied(false)
    }
  }

  async function unlink() {
    setBusy(true)
    setError(undefined)
    try {
      const { error: err, response } = await deleteCounterpartyLink(person.id)
      if (!response.ok) {
        setError(t(errorKey(err)))
        return
      }
      setConfirmingUnlink(false)
      setInvite(undefined)
      await refresh()
    } catch {
      setError(t('errors.unknown'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-3 border-t pt-4">
      <h2 className="text-lg font-semibold">{t('people.linkTitle')}</h2>
      {person.linked_display_name ? (
        <div className="flex flex-col gap-2">
          <p className="text-sm text-muted-foreground">
            {t('people.linkedWith', { name: person.linked_display_name })}
          </p>
          {confirmingUnlink ? (
            <div className="flex flex-wrap gap-2">
              <Button type="button" variant="destructive" size="sm" disabled={busy} onClick={() => void unlink()}>
                {t('people.confirmUnlink')}
              </Button>
              <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => setConfirmingUnlink(false)}>
                {t('settings.cancel')}
              </Button>
            </div>
          ) : (
            <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => setConfirmingUnlink(true)}>
              {t('people.unlink')}
            </Button>
          )}
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <Button type="button" variant="outline" disabled={busy} onClick={() => void createInvite()}>
            {t('people.linkCreate')}
          </Button>
          {invite && (
            <div className="flex flex-col gap-2">
              <div className="flex gap-2">
                <Input readOnly value={invite.url} aria-label={t('people.linkTitle')} onFocus={(e) => e.currentTarget.select()} />
                <Button type="button" variant="secondary" onClick={() => void copyLink()}>
                  {t(copied ? 'people.linkCopied' : 'people.linkCopy')}
                </Button>
              </div>
              <p className="text-xs text-muted-foreground">
                {t('people.linkExpires', { date: formatDate(invite.expiresAt.slice(0, 10), i18n.language) })}
              </p>
            </div>
          )}
        </div>
      )}
      <Notes message={error} />
    </div>
  )
}

export default function PersonPage() {
  const { t } = useTranslation()
  const { id = '' } = useParams()
  const { data: me } = useMe()
  const { data: people, isPending, isError } = usePeople()
  const patch = usePatchPerson(id)
  if (!me) return null
  if (isPending) {
    return (
      <div className="mx-auto flex w-full max-w-sm flex-col gap-2">
        <BackLink to="/people" />
        <Card page className="w-full">
          <CardContent><DetailSkeleton /></CardContent>
        </Card>
      </div>
    )
  }
  if (isError && !people) return <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
  const person = people?.find((p) => p.id === id)
  if (!person) return <NotFoundPage />

  return (
    <div className="mx-auto flex w-full max-w-sm flex-col gap-2">
      <BackLink to="/people" />
      {isError && <p role="alert" className="mb-2 text-sm text-destructive">{t('errors.stale')}</p>}
      <Card page key={person.id} className="w-full">
        <CardHeader>
          <h1 className="text-2xl font-bold tracking-tight wrap-anywhere">{person.name}</h1>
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
          <LinkAccountSection person={person} />
          <NameForm name={person.name} patch={patch} label={t('people.name')} />
          <ArchiveButton archived={person.archived} patch={patch} context="person" />
        </CardContent>
      </Card>
      <section className="mt-4 w-full">
        <h2 className="text-lg font-semibold">{t('entry.list')}</h2>
        <EntryList filter={{ counterparty_id: person.id }} quiet={isError} />
      </section>
    </div>
  )
}
