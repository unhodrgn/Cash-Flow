import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { useMe } from '@/features/auth/useMe'
import { formatDate, todayIn } from '@/features/ledger/date'
import { MoneyField } from '@/features/ledger/MoneyField'
import { amountText, formatMoney, parseAmount } from '@/features/ledger/money'
import { newKey, useAccounts, useLedgerForm, usePatchAccount } from '@/features/ledger/useLedger'
import { debtKinds } from '@/i18n/options'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'
import NotFoundPage from './NotFoundPage'

type Account = components['schemas']['AccountView']

function Notes({ message, notice }: { message?: string; notice?: string }) {
  return (
    <>
      {message && <p role="alert" className="text-sm text-destructive">{message}</p>}
      {notice && <p role="status" className="text-sm">{notice}</p>}
    </>
  )
}

function CompareForm({ account, timezone }: { account: Account; timezone: string }) {
  const { t } = useTranslation()
  const { refetch } = useAccounts()
  const [real, setReal] = useState('')
  const [reason, setReason] = useState('')
  const [key, setKey] = useState(newKey) // a failed save keeps it, so a retry cannot post twice
  const [notice, setNotice] = useState<string>()
  const { save, invalid, busy, fields, message } = useLedgerForm(['amount', 'description'])
  const { currency } = account

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setNotice(undefined)
    const realMinor = parseAmount(real, currency)
    if (realMinor === null) return invalid('amount')
    const done = await save(async () => {
      // The shown balance may be old, e.g. when the reload after the last adjustment failed.
      const { data: accounts, isError } = await refetch()
      const shown = accounts?.find((a) => a.id === account.id)
      if (isError || !shown) return {}
      const amount_minor = realMinor - shown.balance.amount_minor
      if (amount_minor === 0) return { data: 'accounts.matches' }
      const { data, error, response } = await api.POST('/api/v1/entries', {
        params: { header: { 'Idempotency-Key': key } },
        body: { type: 'adjustment', account: account.id, amount: { amount_minor, currency }, occurred_on: todayIn(timezone), description: reason },
      })
      // 200: the entry of an earlier save with this key, not a new one.
      if (response.status === 200 || error?.error.code === 'idempotency_key_reused') {
        setKey(newKey())
        return { error: { error: { code: 'idempotency_key_reused' } } }
      }
      return { data: data && 'accounts.adjusted', error }
    })
    if (!done) return
    setKey(newKey())
    setNotice(done)
    setReal('')
    setReason('')
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <h2 className="font-medium">{t('accounts.compare')}</h2>
      <p className="text-sm text-muted-foreground">{t('accounts.compareHint')}</p>
      <MoneyField signed label={t('accounts.realBalance')} currency={currency} value={real} onChange={setReal} hint={debtKinds.includes(account.kind) ? t('accounts.realDebtHint') : undefined} error={fields.amount} />
      <Field label={t('accounts.reason')} autoComplete="off" required maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} error={fields.description} />
      <Notes message={message} notice={notice && t(notice)} />
      <Button type="submit" disabled={busy}>{t('accounts.adjust')}</Button>
    </form>
  )
}

function NameForm({ account }: { account: Account }) {
  const { t } = useTranslation()
  const [typed, setTyped] = useState<string>()
  const name = typed ?? account.name
  const [saved, setSaved] = useState(false)
  const { save, busy, fields, message } = useLedgerForm(['name'])
  const patch = usePatchAccount(account.id)

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setSaved(false)
    if (!(await save(() => patch({ name })))) return
    setTyped((now) => (now === name ? undefined : now)) // keeps what was typed meanwhile
    setSaved(true)
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <Field label={t('accounts.name')} autoComplete="off" required maxLength={50} value={name} onChange={(e) => setTyped(e.target.value)} error={fields.name} />
      <Notes message={message} notice={saved ? t('settings.saved') : undefined} />
      <Button type="submit" variant="outline" disabled={busy}>{t('accounts.rename')}</Button>
    </form>
  )
}

function OpeningForm({ account }: { account: Account }) {
  const { t, i18n } = useTranslation()
  const { currency } = account
  const [typed, setTyped] = useState<string>()
  const opening = typed ?? amountText(account.opening_balance.amount_minor, currency)
  const [saved, setSaved] = useState(false)
  const { save, invalid, busy, fields, message } = useLedgerForm(['opening_balance'])
  const patch = usePatchAccount(account.id)

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setSaved(false)
    const amount_minor = parseAmount(opening, currency)
    if (amount_minor === null) return invalid('opening_balance')
    if (!(await save(() => patch({ opening_balance: { amount_minor, currency } })))) return
    setTyped((now) => (now === opening ? undefined : now)) // keeps what was typed meanwhile
    setSaved(true)
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <p className="text-sm">{t('accounts.openedOn')}: {formatDate(account.opened_on, i18n.language)}</p>
      <MoneyField signed label={t('accounts.openingBalance')} currency={currency} value={opening} onChange={setTyped} hint={t(debtKinds.includes(account.kind) ? 'accounts.openingDebtHint' : 'accounts.openingHint')} error={fields.opening_balance} />
      <Notes message={message} notice={saved ? t('settings.saved') : undefined} />
      <Button type="submit" variant="outline" disabled={busy}>{t('accounts.changeOpening')}</Button>
    </form>
  )
}

function ArchiveButton({ account }: { account: Account }) {
  const { t } = useTranslation()
  const { save, busy, message } = useLedgerForm([])
  const patch = usePatchAccount(account.id)
  const [asked, setAsked] = useState<boolean>()

  function toggle() {
    const archived = !account.archived
    setAsked(archived)
    void save(() => patch({ archived }))
  }

  return (
    <div className="flex flex-col gap-4">
      {/* A lost answer is no error once the account is as asked. */}
      <Notes message={account.archived === asked ? undefined : message} />
      <Button variant="outline" disabled={busy} onClick={toggle}>
        {t(account.archived ? 'accounts.unarchive' : 'accounts.archive')}
      </Button>
    </div>
  )
}

export default function AccountPage() {
  const { t, i18n } = useTranslation()
  const { id } = useParams()
  const { data: me } = useMe()
  const { data: accounts, isPending, isError } = useAccounts()
  if (!me || isPending) return null
  if (isError && !accounts) return <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
  const account = accounts?.find((a) => a.id === id)
  if (!account) return <NotFoundPage />

  return (
    <>
      {isError && <p role="alert" className="mx-auto mb-4 w-full max-w-sm text-sm text-destructive">{t('errors.stale')}</p>}
      <Card key={account.id} className="mx-auto w-full max-w-sm">
        <CardHeader>
          <h1 className="text-lg font-medium wrap-anywhere">{account.name}</h1>
          <p className="text-muted-foreground">{t(`kinds.${account.kind}`)}{account.archived && ` · ${t('accounts.archived')}`}</p>
          <p>
            {t(debtKinds.includes(account.kind) ? 'accounts.owed' : 'accounts.balance')}:{' '}
            <span className="text-base font-medium tabular-nums">{formatMoney(account.balance, i18n.language)}</span>
          </p>
        </CardHeader>
        <CardContent className="flex flex-col gap-8">
          {!account.archived && <CompareForm account={account} timezone={me.timezone} />}
          <NameForm account={account} />
          {!account.archived && <OpeningForm account={account} />}
          <ArchiveButton account={account} />
        </CardContent>
      </Card>
    </>
  )
}
