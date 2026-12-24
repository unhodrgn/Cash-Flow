import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { useMe } from '@/features/auth/useMe'
import { ProviderLink, RateLine } from '@/features/rates/RateLine'
import { useConvert } from '@/features/rates/useRates'
import { currencies } from '@/i18n/options'
import type { components } from '@/lib/api/schema'
import { formatDate, isDate } from './date'
import { titleOf } from './entryView'
import {
  FRIEND, accepts, accountsFor, applyParsedDraft, categoriesFor, currencyOf, defaults, eventForms, friendsOf, isPurchase, loansFor, mainAmount, myPart, offered, suggestCategory, toDraft, toRequest,
  type Draft, type EventType, type FieldSpec, type Lists,
} from './eventForms'
import { MoneyField } from './MoneyField'
import { amountText, formatMoney, parseAmount } from './money'
import { categoryName } from './names'
import { Notes } from './Notes'
import { OthersField } from './OthersField'
import { PersonField } from './PersonField'
import { QuickParseBar } from './QuickParseBar'
import { useAccounts, useCategories, useCreateEntry, useEntries, useEntry, useLedgerForm, usePeople, useUpdateEntry } from './useLedger'

type Schemas = components['schemas']
type Entry = Schemas['EntryView']

/** What the address of the form can fill in. */
export type Prefill = { type?: string | null; counterparty_id?: string | null; refund_of?: string | null; account_id?: string | null }

const mainTypes: EventType[] = ['expense', 'income', 'transfer']
const moreTypes: EventType[] = ['shared_expense', 'pay_for', 'lend', 'collect', 'borrow', 'repay', 'card_payment', 'card_fee', 'refund', 'deposit_paid', 'deposit_returned', 'exchange']

/** The friends of a purchase, with their part of its refund still to type. */
const partsOf = (purchase?: Entry) => (purchase ? friendsOf(purchase).map((person, i) => ({ id: `${purchase.id}-${i}`, person, amount: '' })) : [])

type Props = {
  prefill?: Prefill
  /** The entry to change; without one the form adds a new entry. */
  entry?: Entry
  /** The type cannot change. */
  keepsType?: boolean
}
type FormProps = Props & Pick<Lists, 'accounts' | 'people' | 'categories'> & { me: Schemas['Me']; recent: Entry[] }

function LoadedForm({ me, recent, prefill = {}, entry, keepsType, ...lists }: FormProps) {
  const { t, i18n } = useTranslation()
  const { accounts, people, categories } = lists
  const accountFor = (type: EventType, id: string) => (accepts(type, id, accounts) ? id : defaults(me, accounts, recent, type).account)

  // Only what was typed or chosen. Until then the date follows today, the category the description, and the
  // friends of a refund its purchase.
  // The account is fixed from the start, so that it never changes under the user's hands. `chosen` is the one to go
  // back to after a type that cannot use it.
  const [typed, setTyped] = useState<Partial<Draft> & Pick<Draft, 'type' | 'account'> & { chosen: string }>(() => {
    if (entry) return { ...toDraft(entry), chosen: toDraft(entry).account }
    const type = prefill.type && Object.hasOwn(eventForms, prefill.type) ? (prefill.type as EventType) : 'expense'
    const account = accountFor(type, prefill.account_id ?? '')
    return { type, account, chosen: account, person: prefill.counterparty_id ?? '', refund_of: prefill.refund_of ?? '' }
  })
  const [saved, setSaved] = useState<Entry>()
  const [parsed, setParsed] = useState<Schemas['ParseResult']>()
  const { create } = useCreateEntry()
  const update = useUpdateEntry(entry?.id ?? '')
  const original = entry && toDraft(entry)
  // The chosen purchase may be an old one, or be pushed off the recent entries by newer ones.
  const linked = useEntry(typed.refund_of)
  const purchases = [...recent, ...(linked.data && !recent.some((e) => e.id === typed.refund_of) ? [linked.data] : [])].filter((e) => isPurchase(e) && e.id !== entry?.id)
  const othersOf = ({ others, type, refund_of }: Partial<Draft>) => others ?? (type === 'refund' ? partsOf(purchases.find((p) => p.id === refund_of)) : [])

  const isIncome = typed.type === 'income'
  const suggestion = suggestCategory(recent.filter((e) => (e.type === 'income') === isIncome), typed.description ?? '')
  const base = defaults(me, accounts, recent, typed.type)
  const { draft, fields: specs, purchase } = offered(
    { ...base, ...typed, occurred_on: typed.occurred_on ?? base.occurred_on, currency: typed.currency ?? base.currency, category: typed.category ?? suggestion ?? '', others: othersOf(typed) },
    { ...lists, purchases, ownCategory: original?.category },
  )
  const purchaseMissing = draft.type === 'refund' && !!typed.refund_of && !purchase
  const currency = currencyOf(draft, accounts)
  const inputs = ['occurred_on', 'description', ...[...eventForms[draft.type], ...specs].flatMap((f) => (f.input === 'person' && f.loans ? [f.name, 'loan'] : [f.name]))]
  const { save, reject, clear, busy, fields: errors, message } = useLedgerForm(inputs)

  const set = (change: Partial<typeof typed>) => setTyped((now) => ({ ...now, ...change }))
  /** A choice that may bring other inputs, so the errors about the old ones go. */
  function choose(change: Partial<typeof typed>) {
    clear()
    set(change)
  }
  const setType = (type: EventType) => choose({ type, account: accountFor(type, typed.chosen) })

  function handleParsed(result: Schemas['ParseResult']) {
    clear()
    setSaved(undefined)
    setParsed(result)
    setTyped((now) => applyParsedDraft(result, accounts, now))
  }

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setSaved(undefined)
    setParsed(undefined)
    if (purchaseMissing) {
      // Without it the refund would lose its link and the friends' parts.
      clear()
      return void linked.refetch()
    }
    const { body, errors } = toRequest(draft, accounts)
    if (errors) return reject(errors)
    const answer = await save(() => (entry ? update(body) : create(body)))
    if (!answer) return
    setSaved(answer)
    if (entry) return
    // Empty again but for the date and the account, and for what was typed meanwhile.
    setTyped((now) => {
      const meanwhile = Object.entries(now).filter(([key, value]) => value !== typed[key as keyof Draft])
      const account = accountFor('expense', draft.account)
      return { type: 'expense', account, chosen: account, occurred_on: typed.occurred_on, currency: typed.currency, ...Object.fromEntries(meanwhile) }
    })
  }

  const label = (name: string) => t(`entry.fields.${name}`, { context: draft.type })
  const accountLabel = (a: Schemas['AccountView']) => ({ value: a.id, label: `${a.name} (${a.currency} · ${t(`kinds.${a.kind}`)})` })
  const purchaseLabel = (p: Entry) => ({
    value: p.id,
    label: [formatDate(p.occurred_on, i18n.language), titleOf(t, p), formatMoney(mainAmount(p.event!), i18n.language)].join(' · '),
  })

  function input(field: FieldSpec) {
    const { name } = field
    const props = { label: label(name), error: errors[name] }
    switch (field.input) {
      case 'money': {
        const inCurrency = field.key === 'second_amount' ? currencyOf({ ...draft, account: draft.second }, accounts) : currency
        const moneyField = <MoneyField {...props} key={name} signed={field.signed} currency={inCurrency} value={draft[field.key]} onChange={(text) => set({ [field.key]: text })} />
        if (draft.type === 'exchange' && name === 'to_amount') {
          const fromCurrency = accounts.find((a) => a.id === draft.account)?.currency
          const toCurrency = accounts.find((a) => a.id === draft.second)?.currency
          return (
            <div key={name} className="flex flex-col gap-2">
              {moneyField}
              <ExchangeSuggestion from={fromCurrency} to={toCurrency} paid={draft.amount} on={draft.occurred_on} onUse={(text) => set({ second_amount: text })} />
            </div>
          )
        }
        return moneyField
      }
      case 'account': {
        const options = [...accountsFor(field, draft, accounts).map(accountLabel), ...(field.friend ? [{ value: FRIEND, label: t('entry.friendPaid') }] : [])]
        return <SelectField {...props} key={name} value={draft[field.key]} onChange={(e) => choose({ [field.key]: e.target.value, ...(field.key === 'account' && { chosen: e.target.value }) })} options={[{ value: '', label: t(options.length > 0 ? 'entry.choose' : 'entry.noAccount') }, ...options]} />
      }
      case 'person':
        return <PersonField {...props} key={name} error={errors[name] ?? (field.loans ? errors.loan : undefined)} value={draft.person} onChange={(id) => set({ person: id })} people={people} loans={field.loans ? loansFor(draft, accounts).map(accountLabel) : undefined} />
      case 'category':
        return <SelectField {...props} key={name} value={draft.category} onChange={(e) => set({ category: e.target.value })} options={[{ value: '', label: t(field.required ? 'entry.choose' : 'entry.toConfirm') }, ...categoriesFor(field, categories, original?.category).map((c) => ({ value: c.key, label: categoryName(t, categories, c) }))]} />
      case 'refund_of':
        return <SelectField {...props} key={name} value={typed.refund_of ?? ''} onChange={(e) => choose({ refund_of: e.target.value, others: undefined })} options={[...(purchaseMissing ? [{ value: typed.refund_of!, label: t('entry.purchaseMissing') }] : []), { value: '', label: t('categoriesPage.noParent') }, ...purchases.map(purchaseLabel)]} />
      case 'currency':
        return <SelectField {...props} key={name} label={t('accounts.currency')} value={draft.currency} onChange={(e) => set({ currency: e.target.value })} options={currencies.map((c) => ({ value: c, label: c }))} />
      case 'direction':
        return <SelectField {...props} key={name} label={t('people.direction')} value={draft.direction} onChange={(e) => set({ direction: e.target.value as Draft['direction'] })} options={[{ value: 'owed_to_me', label: t('people.theyOweMe') }, { value: 'owed_by_me', label: t('people.iOweThem') }]} />
      case 'others':
        return <OthersField key={name} error={errors[name]} value={draft.others} onChange={(update) => setTyped((now) => ({ ...now, others: update(othersOf(now)) }))} people={people} currency={currency} myPart={myPart(draft, currency)} />
    }
  }

  // The description comes right after the amount, so a quick entry is amount, description, Save.
  const top = specs.findIndex((f) => f.input === 'money') + 1
  const notice = saved?.event && (
    <>
      {t('entry.saved', { what: titleOf(t, saved), amount: formatMoney(mainAmount(saved.event), i18n.language) })}{' '}
      <Link to={`/entries/${saved.id}`} className="underline">{t('entry.open')}</Link>
    </>
  )
  const typePicker = (
    <>
      <div role="group" aria-label={t('accounts.kind')} className="flex gap-2">
        {mainTypes.map((type) => (
          <Button key={type} className="flex-auto" variant={draft.type === type ? 'default' : 'outline'} aria-pressed={draft.type === type} onClick={() => setType(type)}>
            {t(`entry.types.${type}`)}
          </Button>
        ))}
      </div>
      <SelectField
        label={t('entry.more')}
        value={mainTypes.includes(draft.type) ? '' : draft.type}
        onChange={(e) => setType((e.target.value || 'expense') as EventType)}
        options={[{ value: '', label: t('entry.choose') }, ...[...new Set([...moreTypes, draft.type, original?.type ?? draft.type])].filter((type) => !mainTypes.includes(type)).map((type) => ({ value: type, label: t(`entry.types.${type}`) }))]}
      />
    </>
  )
  return (
    <div className="flex flex-col gap-4">
      {!entry && <QuickParseBar result={parsed} onApply={handleParsed} />}
      <form onSubmit={submit} className="flex flex-col gap-4">
        {!keepsType && typePicker}
        {specs.slice(0, top).map(input)}
        <Field label={t('entry.description')} autoComplete="off" maxLength={500} value={draft.description} onChange={(e) => set({ description: e.target.value })} error={errors.description} />
        {specs.slice(top).map(input)}
        <Field label={t('people.date')} type="date" value={draft.occurred_on} onChange={(e) => set({ occurred_on: e.target.value })} error={errors.occurred_on} />
        {purchase && <RefundWarning purchase={purchase} except={entry?.id} amount_minor={parseAmount(draft.amount, currency)} currency={currency} />}
        <Notes message={message ?? (purchaseMissing ? t('entry.purchaseMissing') : undefined)} notice={entry ? saved && t('settings.saved') : notice} />
        <Button type="submit" disabled={busy}>{t('settings.save')}</Button>
      </form>
    </div>
  )
}

/** Suggests the received amount in a currency exchange; never fills it without the button. */
function ExchangeSuggestion({ from, to, paid, on, onUse }: { from?: string; to?: string; paid: string; on: string; onUse: (text: string) => void }) {
  const { t, i18n } = useTranslation()
  const amount_minor = from ? parseAmount(paid, from) : null
  const params = from && to && from !== to && amount_minor !== null && amount_minor > 0 && isDate(on) ? { amount_minor, from, to, on } : undefined
  const { data } = useConvert(params)
  if (!data?.amount || !data.rate) return null
  return (
    <div className="flex flex-col gap-1.5 rounded-lg border p-2.5 text-sm">
      <p>{t('entry.aboutAmount', { amount: formatMoney(data.amount, i18n.language) })}</p>
      <p className="text-xs text-muted-foreground"><RateLine rate={data.rate} on={on} /></p>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <Button type="button" variant="outline" size="sm" onClick={() => onUse(amountText(data.amount!.amount_minor, data.amount!.currency))}>
          {t('entry.useAmount')}
        </Button>
        {data.rate.source === 'exchange_rate_api' && <ProviderLink />}
      </div>
    </div>
  )
}

/** Warns when the refunds of a purchase become more than its price (decision 0003, Q14). */
function RefundWarning({ purchase, except, amount_minor, currency }: { purchase: Entry; except?: string; amount_minor: number | null; currency: string }) {
  const { t, i18n } = useTranslation()
  // shortcut: reads the first 50 refunds, load the other pages if a purchase ever has more.
  const { data } = useEntries({ refund_of: purchase.id })
  const price = mainAmount(purchase.event!)
  const before = (data?.pages[0].items ?? []).filter((r) => r.id !== except).map((r) => mainAmount(r.event!)).filter((m) => m.currency === price.currency)
  const total = before.reduce((sum, m) => sum + m.amount_minor, amount_minor ?? 0)
  if (!amount_minor || currency !== price.currency || total <= price.amount_minor) return null
  return <p role="status" className="text-sm">{t('entry.refundsAbove', { price: formatMoney(price, i18n.language) })}</p>
}

/** The form for a new entry or a change of one, once everything it offers has loaded. */
export function EntryForm(props: Props) {
  const { t } = useTranslation()
  const { data: me } = useMe()
  const accounts = useAccounts()
  const people = usePeople()
  const categories = useCategories()
  const entries = useEntries()
  const recent = entries.data?.pages[0].items ?? []
  const refund_of = props.entry?.refund_of ?? props.prefill?.refund_of ?? undefined
  const linked = useEntry(refund_of)

  // Not `isLoading`: a purchase that was not found loads again after a save, and must not close the form.
  if (!me || (refund_of && !linked.isFetched) || [accounts, people, categories, entries].some((q) => q.isPending)) return null
  if (!accounts.data || !people.data || !categories.data || !entries.data) return <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
  return <LoadedForm {...props} me={me} accounts={accounts.data} people={people.data} categories={categories.data} recent={recent} />
}
