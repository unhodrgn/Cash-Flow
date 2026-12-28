import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { BackLink } from '@/components/ui/back-link'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { ConfirmDeleteBox } from '@/components/ui/confirm-delete'
import { ListSkeleton } from '@/components/ui/skeleton'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { useMe } from '@/features/auth/useMe'
import { formatDate, todayIn } from '@/features/ledger/date'
import { amountText, formatMoney, parseAmount } from '@/features/ledger/money'
import { nameOfCategory } from '@/features/ledger/names'
import { Notes } from '@/features/ledger/Notes'
import { useAccounts, useCategories, useLedgerForm } from '@/features/ledger/useLedger'
import { createBill, deleteBill, skipBill, updateBill, useBills, usePayBill } from '@/features/planning/usePlanning'
import { currencies } from '@/i18n/options'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']
type Bill = Schemas['BillView']

const payableKinds = ['bank', 'cash', 'wallet', 'credit_card']
const frequencies: Schemas['BillFrequency'][] = ['weekly', 'monthly', 'quarterly', 'yearly']

function dueBadgeClass(state: Schemas['BillDueState']) {
  if (state === 'overdue') return 'bg-negative-soft text-destructive'
  if (state === 'due_today' || state === 'due_soon') return 'bg-warning-soft text-warning-text'
  return 'bg-muted text-muted-foreground'
}

function BillForm({
  me,
  bill,
  accounts,
  categories,
  onDone,
}: {
  me: Schemas['Me']
  bill?: Bill
  accounts: Schemas['AccountView'][]
  categories: Schemas['Category'][]
  onDone: () => void
}) {
  const { t } = useTranslation()
  const today = todayIn(me.timezone)
  const expenseCategories = categories.filter(
    (c) => c.kind === 'expense' && c.key !== 'uncategorised' && (!c.archived || c.key === bill?.category_key),
  )
  const [name, setName] = useState(bill?.name ?? '')
  const [currency, setCurrency] = useState(bill?.amount.currency ?? me.base_currency)
  const [amount, setAmount] = useState(bill ? amountText(bill.amount.amount_minor, bill.amount.currency) : '')
  const [categoryKey, setCategoryKey] = useState(bill?.category_key ?? expenseCategories[0]?.key ?? 'rent')
  const [accountId, setAccountId] = useState(bill?.account_id ?? '')
  const [frequency, setFrequency] = useState<Schemas['BillFrequency']>(bill?.frequency ?? 'monthly')
  const [nextDueOn, setNextDueOn] = useState(bill?.next_due_on ?? today)
  const [dueDay, setDueDay] = useState(bill ? String(bill.due_day) : '')
  const [remindDays, setRemindDays] = useState(String(bill?.remind_days_before ?? 3))
  const [note, setNote] = useState(bill?.note ?? '')

  const form = useLedgerForm([
    'name',
    'amount_minor',
    'currency',
    'category_key',
    'account_id',
    'frequency',
    'next_due_on',
    'due_day',
    'remind_days_before',
    'note',
  ])

  const matchingAccounts = accounts.filter(
    (a) => payableKinds.includes(a.kind) && a.currency === currency && (!a.archived || a.id === bill?.account_id),
  )

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    const minor = parseAmount(amount, currency)
    if (minor === null) {
      form.invalid('amount_minor')
      return
    }
    if (minor <= 0) {
      form.reject({ amount_minor: 'not_positive' })
      return
    }
    const parsedDueDay = dueDay.trim() ? Number(dueDay) : undefined
    const parsedRemind = remindDays.trim() ? Number(remindDays) : 3
    if (parsedDueDay !== undefined && (!Number.isInteger(parsedDueDay) || parsedDueDay < 1 || parsedDueDay > 31)) {
      form.invalid('due_day')
      return
    }
    if (!Number.isInteger(parsedRemind) || parsedRemind < 0 || parsedRemind > 30) {
      form.invalid('remind_days_before')
      return
    }

    const base = {
      name,
      category_key: categoryKey,
      account_id: accountId || null,
      amount_minor: minor,
      currency,
      frequency,
      due_day: parsedDueDay ?? null,
      next_due_on: nextDueOn,
      remind_days_before: parsedRemind,
      note: note.trim() || null,
    }
    const saved = await form.save(() =>
      bill ? updateBill(bill.id, { ...base, active: bill.active }) : createBill(base),
    )
    if (saved) onDone()
  }

  return (
    <Card>
      <CardHeader>
        <h2 className="text-lg font-semibold">{bill ? t('bills.edit') : t('bills.add')}</h2>
      </CardHeader>
      <CardContent>
        <form onSubmit={submit} className="flex flex-col gap-3">
          <Field label={t('bills.name')} required maxLength={50} value={name} onChange={(e) => setName(e.target.value)} error={form.fields.name} />
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <SelectField
              label={t('bills.currency')}
              value={currency}
              onChange={(e) => {
                setCurrency(e.target.value)
                setAccountId('')
              }}
              options={currencies.map((c) => ({ value: c, label: c }))}
              error={form.fields.currency}
            />
            <Field label={t('bills.amount')} inputMode="decimal" required value={amount} onChange={(e) => setAmount(e.target.value)} error={form.fields.amount_minor} />
          </div>
          <SelectField
            label={t('bills.category')}
            value={categoryKey}
            onChange={(e) => setCategoryKey(e.target.value)}
            options={expenseCategories.map((c) => ({ value: c.key, label: nameOfCategory(t, categories, c.key) }))}
            error={form.fields.category_key}
          />
          <SelectField
            label={t('bills.account')}
            value={accountId}
            onChange={(e) => setAccountId(e.target.value)}
            options={[
              { value: '', label: t('bills.noAccount') },
              ...matchingAccounts.map((a) => ({ value: a.id, label: a.name })),
            ]}
            error={form.fields.account_id}
          />
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <SelectField
              label={t('bills.frequency')}
              value={frequency}
              onChange={(e) => setFrequency(e.target.value as Schemas['BillFrequency'])}
              options={frequencies.map((f) => ({ value: f, label: t(`bills.frequencies.${f}`) }))}
              error={form.fields.frequency}
            />
            <Field label={t('bills.nextDueOn')} type="date" required value={nextDueOn} onChange={(e) => setNextDueOn(e.target.value)} error={form.fields.next_due_on} />
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Field label={t('bills.dueDay')} inputMode="numeric" value={dueDay} onChange={(e) => setDueDay(e.target.value)} error={form.fields.due_day} />
            <Field label={t('bills.remindDays')} inputMode="numeric" value={remindDays} onChange={(e) => setRemindDays(e.target.value)} error={form.fields.remind_days_before} />
          </div>
          <Field label={t('bills.note')} maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} error={form.fields.note} />
          <Notes message={form.message} />
          <div className="flex flex-wrap gap-2">
            <Button type="submit" size="lg" disabled={form.busy}>{t('settings.save')}</Button>
            <Button type="button" variant="outline" size="lg" onClick={onDone}>{t('budgets.cancel')}</Button>
          </div>
        </form>
      </CardContent>
    </Card>
  )
}

function PayBillForm({
  me,
  bill,
  accounts,
  onDone,
}: {
  me: Schemas['Me']
  bill: Bill
  accounts: Schemas['AccountView'][]
  onDone: () => void
}) {
  const { t } = useTranslation()
  const { pay } = usePayBill()
  const openAccounts = accounts.filter(
    (a) => !a.archived && payableKinds.includes(a.kind) && a.currency === bill.amount.currency,
  )
  const [amount, setAmount] = useState(amountText(bill.amount.amount_minor, bill.amount.currency))
  const [occurredOn, setOccurredOn] = useState(todayIn(me.timezone))
  const [accountId, setAccountId] = useState(() =>
    openAccounts.some((a) => a.id === bill.account_id) ? (bill.account_id ?? '') : '',
  )
  const [description, setDescription] = useState(bill.name)
  const form = useLedgerForm(['amount_minor', 'occurred_on', 'account_id', 'description'])

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    const minor = parseAmount(amount, bill.amount.currency)
    if (minor === null) {
      form.invalid('amount_minor')
      return
    }
    if (minor <= 0) {
      form.reject({ amount_minor: 'not_positive' })
      return
    }
    if (!accountId) {
      form.reject({ account_id: 'required' })
      return
    }
    const saved = await form.save(() =>
      pay(bill.id, {
        amount_minor: minor,
        occurred_on: occurredOn,
        account_id: accountId,
        description: description.trim() || bill.name,
      }),
    )
    if (saved) onDone()
  }

  return (
    <form onSubmit={submit} className="mt-2 flex flex-col gap-3 rounded-xl bg-muted/30 p-3 shadow-soft">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label={t('bills.amount')} inputMode="decimal" required value={amount} onChange={(e) => setAmount(e.target.value)} error={form.fields.amount_minor} />
        <Field label={t('bills.paymentDate')} type="date" required value={occurredOn} onChange={(e) => setOccurredOn(e.target.value)} error={form.fields.occurred_on} />
      </div>
      <SelectField
        label={t('bills.account')}
        value={accountId}
        onChange={(e) => setAccountId(e.target.value)}
        options={[
          { value: '', label: t('bills.noAccount') },
          ...openAccounts.map((a) => ({ value: a.id, label: a.name })),
        ]}
        error={form.fields.account_id}
      />
      <Field label={t('bills.paymentDescription')} maxLength={500} value={description} onChange={(e) => setDescription(e.target.value)} error={form.fields.description} />
      <Notes message={form.message} />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="lg" disabled={form.busy}>{t('bills.confirmPayment')}</Button>
        <Button type="button" variant="outline" size="lg" onClick={onDone}>{t('budgets.cancel')}</Button>
      </div>
    </form>
  )
}

function Bills({ me }: { me: Schemas['Me'] }) {
  const { t, i18n } = useTranslation()
  const bills = useBills()
  const accounts = useAccounts()
  const categories = useCategories()
  const action = useLedgerForm([])
  const [adding, setAdding] = useState(false)
  const [editingId, setEditingId] = useState<string>()
  const [payingId, setPayingId] = useState<string>()
  const [confirmDeleteId, setConfirmDeleteId] = useState<string>()

  const failed = bills.isError || accounts.isError || categories.isError
  const hasAll = !!bills.data && !!accounts.data && !!categories.data
  const activeBills = bills.data?.filter((b) => b.active) ?? []
  const pausedBills = bills.data?.filter((b) => !b.active) ?? []

  function toggleActive(bill: Bill) {
    void action.save(() =>
      updateBill(bill.id, {
        name: bill.name,
        category_key: bill.category_key,
        account_id: bill.account_id ?? null,
        amount_minor: bill.amount.amount_minor,
        currency: bill.amount.currency,
        frequency: bill.frequency,
        due_day: bill.due_day,
        next_due_on: bill.next_due_on,
        remind_days_before: bill.remind_days_before,
        active: !bill.active,
        note: bill.note ?? null,
      }),
    )
  }

  function remove(bill: Bill) {
    setConfirmDeleteId(undefined)
    void action.save(() => deleteBill(bill.id))
  }

  const accountName = (id?: string | null) => accounts.data?.find((a) => a.id === id)?.name

  function renderBill(bill: Bill) {
    const editing = editingId === bill.id
    const paying = payingId === bill.id
    const suggested = accountName(bill.account_id)
    if (editing && accounts.data && categories.data) {
      return (
        <li key={bill.id}>
          <BillForm me={me} bill={bill} accounts={accounts.data} categories={categories.data} onDone={() => setEditingId(undefined)} />
        </li>
      )
    }
    return (
      <li key={bill.id} className="flex flex-col gap-3 py-4">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-medium wrap-anywhere">{bill.name}</span>
              <span className={`rounded-full px-2 py-0.5 text-xs font-medium ${dueBadgeClass(bill.due_state)}`}>
                {t(`bills.dueStates.${bill.due_state}`)}
              </span>
            </div>
            <p className="text-sm text-muted-foreground">
              {categories.data ? nameOfCategory(t, categories.data, bill.category_key) : bill.category_key}
              {' · '}
              {t(`bills.frequencies.${bill.frequency}`)}
              {' · '}
              {formatDate(bill.next_due_on, i18n.language)}
              {suggested ? ` · ${suggested}` : ''}
            </p>
            {bill.last_occurrence && (
              <p className="text-xs text-muted-foreground">
                {bill.last_occurrence.status === 'paid'
                  ? t('bills.lastPaid', { date: formatDate(bill.last_occurrence.due_on, i18n.language) })
                  : t('bills.lastSkipped', { date: formatDate(bill.last_occurrence.due_on, i18n.language) })}
              </p>
            )}
          </div>
          <span className="shrink-0 text-lg font-semibold tabular-nums">{formatMoney(bill.amount, i18n.language)}</span>
        </div>

        <div className="flex flex-wrap justify-between gap-2">
          {bill.active && (
            <div className="flex flex-wrap gap-2">
              {/* Green only when it is time to pay. */}
              <Button type="button" variant={bill.due_state === 'upcoming' ? 'outline' : 'default'} size="sm" onClick={() => setPayingId(paying ? undefined : bill.id)}>
                {t('bills.recordPayment')}
              </Button>
              <Button type="button" variant="outline" size="sm" disabled={action.busy} onClick={() => void action.save(() => skipBill(bill.id))}>
                {t('bills.skip')}
              </Button>
            </div>
          )}
          <div className="-mx-3 flex flex-wrap text-muted-foreground">
            <Button type="button" variant="ghost" size="sm" onClick={() => setEditingId(bill.id)}>
              {t('bills.edit')}
            </Button>
            <Button type="button" variant="ghost" size="sm" disabled={action.busy} onClick={() => toggleActive(bill)}>
              {bill.active ? t('bills.pause') : t('bills.resume')}
            </Button>
            <Button type="button" variant="ghost" size="sm" disabled={action.busy} onClick={() => setConfirmDeleteId(bill.id)}>
              {t('entry.delete')}
            </Button>
          </div>
        </div>

        {confirmDeleteId === bill.id && (
          <ConfirmDeleteBox
            prompt={t('bills.confirmDelete')}
            confirmLabel={t('settings.confirmDeleteAction')}
            cancelLabel={t('settings.cancel')}
            busy={action.busy}
            size="sm"
            onConfirm={() => remove(bill)}
            onCancel={() => setConfirmDeleteId(undefined)}
          />
        )}

        {paying && accounts.data && (
          <PayBillForm me={me} bill={bill} accounts={accounts.data} onDone={() => setPayingId(undefined)} />
        )}
      </li>
    )
  }

  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <div className="flex flex-col gap-1">
        <BackLink to="/settings" />
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h1 className="text-2xl font-bold tracking-tight">{t('bills.title')}</h1>
          <Button type="button" size="sm" onClick={() => setAdding((v) => !v)} disabled={!hasAll}>
            {t('bills.add')}
          </Button>
        </div>
      </div>

      <Notes message={failed ? t(hasAll ? 'errors.stale' : 'errors.unknown') : action.message} />

      {bills.isPending && !bills.data && <ListSkeleton rows={4} />}

      {adding && accounts.data && categories.data && (
        <BillForm me={me} accounts={accounts.data} categories={categories.data} onDone={() => setAdding(false)} />
      )}

      {bills.data && bills.data.length === 0 && !adding && (
        <p className="text-muted-foreground">{t('bills.empty')}</p>
      )}

      {activeBills.length > 0 && (
        <ul className="divide-y">{activeBills.map(renderBill)}</ul>
      )}

      {pausedBills.length > 0 && (
        <details>
          <summary className="font-medium">{t('bills.pausedSection')}</summary>
          <ul className="divide-y">{pausedBills.map(renderBill)}</ul>
        </details>
      )}
    </div>
  )
}

export default function BillsPage() {
  const { data: me } = useMe()
  return me ? <Bills me={me} /> : null
}
