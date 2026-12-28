import { accountKinds, assetKinds } from '@/i18n/options'
import type { components } from '@/lib/api/schema'
import { todayIn } from './date'
import { amountText, parseAmount, type Money } from './money'

type Schemas = components['schemas']
type Account = Schemas['AccountView']
type Entry = Schemas['EntryView']
export type Event = NonNullable<Entry['event']>

/** What the form can record. A forgiven debt is an `expense` to the API, but has a form of its own. */
export type EventType = Event['type'] | 'forgiven'

/** `account` of an expense that a friend paid. */
export const FRIEND = 'friend'

/** The form as typed. It is the same for every type, so switching the type keeps what both have. */
export type Draft = {
  type: EventType
  occurred_on: string
  description: string
  amount: string
  /** The own account whose currency the amount is in. */
  account: string
  /** The other own account. */
  second: string
  /** What arrives in `second`, in its currency. */
  second_amount: string
  /** A fee or interest. */
  fee: string
  /** A person, or a loan where the type allows one. */
  person: string
  /** For a type without an own account. */
  currency: string
  category: string
  refund_of: string
  /** `id` tells the rows apart on the screen. */
  others: { id: string; person: string; amount: string }[]
  direction: Schemas['Direction']
}

/** One input: `name` is its field in the API, `key` where the draft keeps it. */
export type FieldSpec =
  | { input: 'money'; name: string; key: 'amount' | 'second_amount' | 'fee'; optional?: boolean; signed?: boolean }
  | { input: 'account'; name: string; key: 'account' | 'second'; kinds: string[]; friend?: boolean }
  | { input: 'person'; name: string; loans?: boolean }
  | { input: 'category'; name: 'category' | 'source'; kind: 'expense' | 'income'; required?: boolean }
  | { input: 'currency' | 'direction' | 'refund_of' | 'others'; name: string }

type AccountField = Extract<FieldSpec, { input: 'account' }>
type CategoryField = Extract<FieldSpec, { input: 'category' }>

const payingKinds = [...assetKinds, 'credit_card']

const money = (name: string, key: 'amount' | 'second_amount' = 'amount'): FieldSpec => ({ input: 'money', name, key })
const charge = (name: string): FieldSpec => ({ input: 'money', name, key: 'fee', optional: true })
const own = (name: string, kinds = assetKinds): AccountField => ({ input: 'account', name, key: 'account', kinds })
const second = (name: string, kinds = assetKinds): AccountField => ({ input: 'account', name, key: 'second', kinds })
const person = (name = 'counterparty_id'): FieldSpec => ({ input: 'person', name })
const lender: FieldSpec = { input: 'person', name: 'counterparty_id', loans: true }
const category: FieldSpec = { input: 'category', name: 'category', kind: 'expense' }
const currency: FieldSpec = { input: 'currency', name: 'currency' }

/** What each type shows, besides the date and the description. */
export const eventForms: Record<EventType, FieldSpec[]> = {
  expense: [money('amount'), { ...own('from', payingKinds), friend: true }, category],
  income: [money('amount'), own('to'), { input: 'category', name: 'source', kind: 'income', required: true }],
  transfer: [money('amount'), own('from'), second('to'), charge('fee')],
  shared_expense: [money('amount'), own('from', payingKinds), category, { input: 'others', name: 'others' }],
  pay_for: [money('amount'), own('from', payingKinds), person()],
  lend: [money('amount'), own('from'), person()],
  collect: [money('amount'), own('to'), person()],
  borrow: [money('amount'), own('to'), lender],
  repay: [money('principal'), own('from'), lender, charge('interest')],
  card_payment: [money('amount'), second('card', ['credit_card']), own('from')],
  card_fee: [money('amount'), own('card', ['credit_card'])],
  refund: [money('amount'), own('to', payingKinds), { input: 'refund_of', name: 'refund_of' }, category, { input: 'others', name: 'others' }],
  deposit_paid: [money('amount'), own('from'), second('deposit', ['deposit'])],
  deposit_returned: [money('amount'), own('to'), second('deposit', ['deposit'])],
  exchange: [own('from'), money('from_amount'), second('to'), money('to_amount', 'second_amount'), charge('fee')],
  forgiven: [person('forgiven'), currency, money('amount'), { ...category, required: true }],
  opening_balance: [person(), { input: 'direction', name: 'direction' }, currency, money('amount')],
  adjustment: [own('account', accountKinds), { input: 'money', name: 'amount', key: 'amount', signed: true }],
}

/** The inputs the draft needs now. `purchase` is the one a refund links to. */
function fieldsFor(draft: Draft, accounts: Account[], purchase?: Entry): FieldSpec[] {
  const fields = eventForms[draft.type]
  if (draft.type === 'expense' && draft.account === FRIEND) {
    return fields.flatMap((f) => (f.input === 'account' ? [f, person('paid_by'), currency] : [f]))
  }
  if (draft.type !== 'refund') return fields
  if (!purchase) return fields.filter((f) => f.input !== 'others')
  // A refund takes the category of its purchase. What was paid for a friend has none, so the user's part needs one.
  const mine = purchase.type === 'pay_for' && (myPart(draft, currencyOf(draft, accounts)) ?? 0) > 0
  return fields
    .filter((f) => (f.input === 'category' ? mine : f.input !== 'others' || friendsOf(purchase).length > 0))
    .map((f) => (f.input === 'category' ? { ...f, required: true } : f))
}

export type Lists = { accounts: Account[]; people: Schemas['Counterparty'][]; categories: Schemas['Category'][]; purchases: Entry[]; ownCategory?: string }

/** The categories to choose from: the open ones, and `own`, which the entry already has. Without one an entry is
 * "to confirm", so `uncategorised` is no choice. */
export const categoriesFor = ({ kind }: Pick<CategoryField, 'kind'>, categories: Schemas['Category'][], own?: string) =>
  categories.filter((c) => c.kind === kind && (!c.archived || c.key === own) && c.key !== 'uncategorised')

/** The draft without what its inputs do not offer (any more), so what is sent is what is shown; and those inputs. */
export function offered(typed: Draft, { accounts, people, categories, purchases, ownCategory }: Lists): { draft: Draft; fields: FieldSpec[]; purchase?: Entry } {
  const purchase = typed.type === 'refund' ? purchases.find((p) => p.id === typed.refund_of) : undefined
  const draft = { ...typed, refund_of: purchase?.id ?? '', account: accepts(typed.type, typed.account, accounts) ? typed.account : '' }
  const isOpen = (id: string) => people.some((p) => p.id === id && !p.archived)
  const fields = fieldsFor(draft, accounts, purchase)
  draft.others = fields.some((f) => f.input === 'others') ? draft.others.map((o) => (isOpen(o.person) ? o : { ...o, person: '' })) : []

  const second = fields.find((f) => f.input === 'account' && f.key === 'second') as AccountField | undefined
  if (!second || !accountsFor(second, draft, accounts).some((a) => a.id === draft.second)) draft.second = ''
  const category = fields.find((f) => f.input === 'category')
  if (!category || !categoriesFor(category, categories, ownCategory).some((c) => c.key === draft.category)) draft.category = ''
  const person = fields.find((f) => f.input === 'person')
  if (!isOpen(draft.person) && !(person?.loans && loansFor(draft, accounts).some((a) => a.id === draft.person))) draft.person = ''
  return { draft, fields, purchase }
}

/** Whether a refund can link to it. */
export const isPurchase = (e: Entry) => ['expense', 'shared_expense', 'pay_for'].includes(e.type) && e.status !== 'void'

/** The friends who have a part in a purchase. */
export function friendsOf({ event }: Entry): string[] {
  if (event?.type === 'shared_expense') return event.others.map((o) => o.counterparty_id)
  return event?.type === 'pay_for' ? [event.counterparty_id] : []
}

/** The open accounts to choose from; the second one depends on the first. */
export function accountsFor(field: AccountField, draft: Draft, accounts: Account[]): Account[] {
  const open = accounts.filter((a) => !a.archived && field.kinds.includes(a.kind))
  if (field.key === 'account') return open
  const currency = currencyOf(draft, accounts)
  return open.filter((a) => a.id !== draft.account && (a.currency === currency) === (draft.type !== 'exchange'))
}

/** The open loans in the currency of the draft. */
export const loansFor = (draft: Draft, accounts: Account[]) => accounts.filter((a) => a.kind === 'loan' && !a.archived && a.currency === currencyOf(draft, accounts))

/** The currency of the draft's amount. */
export const currencyOf = (draft: Draft, accounts: Account[]) => accounts.find((a) => a.id === draft.account)?.currency ?? draft.currency

/** What the friends leave of the amount; null while something does not parse. */
export function myPart(draft: Draft, currency: string): number | null {
  const parts = draft.others.filter((o) => o.amount.trim()).map((o) => parseAmount(o.amount, currency))
  return parts.reduce((rest, part) => (rest === null || part === null ? null : rest - part), parseAmount(draft.amount, currency))
}

/** The request the draft stands for, or the reason of each field that is wrong. */
export function toRequest(draft: Draft, accounts: Account[]): { body: Schemas['NewEntryRequest']; errors?: undefined } | { body?: undefined; errors: Record<string, string> } {
  const errors: Record<string, string> = {}
  const currency = currencyOf(draft, accounts)
  const event: Record<string, unknown> = {}

  function amountOf(name: string, text: string, currency: string): Money | undefined {
    const amount_minor = parseAmount(text, currency)
    if (amount_minor === null) errors[name] = text.trim() ? 'invalid' : 'required'
    else return { amount_minor, currency }
  }
  function chosen(name: string, id: string) {
    if (!id) errors[name] = 'required'
    return id
  }

  for (const field of eventForms[draft.type]) {
    const { name } = field
    if (field.input === 'money') {
      const text = draft[field.key]
      const amount = field.optional && !text.trim() ? null : amountOf(name, text, field.key === 'second_amount' ? currencyOf({ ...draft, account: draft.second }, accounts) : currency)
      event[name] = field.optional && amount?.amount_minor === 0 ? null : amount
    } else if (field.input === 'account') {
      const friend = field.friend && draft.account === FRIEND
      event[name] = friend ? null : chosen(name, draft[field.key])
      if (friend) event.paid_by = chosen('paid_by', draft.person)
    } else if (field.input === 'person') {
      const loan = field.loans && accounts.some((a) => a.id === draft.person)
      if (field.loans) event.loan = loan ? draft.person : null
      event[name] = loan ? null : chosen(name, draft.person)
    } else if (field.input === 'category') {
      event[name] = field.required ? chosen(name, draft.category) : draft.category || null
    } else if (field.input === 'refund_of') {
      event.refund_of = draft.refund_of || null
    } else if (field.input === 'direction') {
      event.direction = draft.direction
    } else if (field.input === 'others') {
      // In a refund, a friend without a part is typed as 0. A blank row stays, as an error: it stands for a friend
      // of the bill whose part is not known.
      const rows = draft.others.filter((o) => (draft.type === 'refund' ? parseAmount(o.amount, currency) !== 0 : o.person || o.amount.trim()))
      event.others = rows.map((o) => ({ counterparty_id: chosen(name, o.person), amount: amountOf(name, o.amount, currency) }))
      if (draft.type === 'shared_expense' && rows.length === 0) errors[name] = 'required'
    }
  }

  if (draft.type === 'expense' || draft.type === 'forgiven') {
    Object.assign(event, { from: null, paid_by: null, forgiven: null, ...event })
  }
  // The API asks for the category of a refund that has no purchase to take it from.
  if (draft.type === 'refund' && !draft.refund_of) event.category ??= 'uncategorised'
  if (!draft.occurred_on) errors.occurred_on = 'required'
  if (Object.keys(errors).length > 0) return { errors }
  const type = draft.type === 'forgiven' ? 'expense' : draft.type
  return { body: { ...event, type, occurred_on: draft.occurred_on, description: draft.description } as Schemas['NewEntryRequest'] }
}

const emptyDraft: Omit<Draft, 'occurred_on' | 'currency'> = {
  type: 'expense', description: '', amount: '', account: '', second: '', second_amount: '', fee: '', person: '', category: '', refund_of: '', others: [], direction: 'owed_to_me',
}

/** The draft that gives this entry again. Not for an own account's opening balance, which has no `event`. */
export function toDraft(entry: Entry): Draft {
  const event = entry.event!
  const type = event.type === 'expense' && event.forgiven ? 'forgiven' : event.type
  const fields = event as Partial<Record<string, unknown>>
  const text = (name: string) => (fields[name] as string | null | undefined) ?? ''
  const main = mainAmount(event)
  const draft: Draft = { ...emptyDraft, type, occurred_on: entry.occurred_on, description: entry.description, currency: main.currency }
  for (const field of eventForms[type]) {
    if (field.input === 'money') {
      const amount = fields[field.name] as Money | null | undefined
      if (amount) draft[field.key] = amountText(amount.amount_minor, amount.currency)
    } else if (field.input === 'account') {
      draft[field.key] = text(field.name)
      if (field.friend && text('paid_by')) Object.assign(draft, { account: FRIEND, person: text('paid_by') })
    } else if (field.input === 'person') {
      draft.person = text(field.name) || text('loan')
    } else if (field.input === 'category') {
      draft.category = text(field.name) === 'uncategorised' ? '' : text(field.name)
    }
  }
  if (event.type === 'refund') draft.refund_of = event.refund_of ?? ''
  if (event.type === 'opening_balance') draft.direction = event.direction
  if ('others' in event) {
    draft.others = (event.others ?? []).map((o, i) => ({ id: `${i}`, person: o.counterparty_id, amount: amountText(o.amount.amount_minor, o.amount.currency) }))
  }
  return draft
}

/** The amount that stands for the whole event. */
export function mainAmount(event: Event): Money {
  if (event.type === 'repay') return event.principal
  return event.type === 'exchange' ? event.from_amount : event.amount
}

/** Whether the type can use this account as its first one. */
export function accepts(type: EventType, id: string, accounts: Account[]): boolean {
  const field = eventForms[type].find((f) => f.input === 'account' && f.key === 'account') as AccountField | undefined
  if (!field) return false
  return !!(field.friend && id === FRIEND) || accounts.some((a) => a.id === id && !a.archived && field.kinds.includes(a.kind))
}

/** A new form (decision 0005, 8). `recent` are the last entries, newest first. */
export function defaults(me: Schemas['Me'], accounts: Account[], recent: Entry[], type: EventType = 'expense', now?: Date): Draft {
  const usable = accounts.filter((a) => accepts(type, a.id, accounts))
  const lastUsed = recent.filter((e) => e.event).map((e) => toDraft(e).account).find((id) => usable.some((a) => a.id === id))
  const only = usable.length === 1 ? usable[0].id : ''
  const account = lastUsed ?? usable.find((a) => a.currency === me.base_currency)?.id ?? only
  return { ...emptyDraft, type, occurred_on: todayIn(me.timezone, now), currency: me.base_currency, account }
}

// NFKC, because a keyboard may send an accent as a character of its own.
const plain = (text: string) => text.normalize('NFKC').toLowerCase().replace(/\s/g, '')

/** The category, or income source, last used with this description. */
export function suggestCategory(recent: Entry[], description: string): string | undefined {
  const wanted = plain(description)
  if (!wanted) return undefined
  return recent
    .filter((e) => e.event && plain(e.description) === wanted)
    .map((e) => toDraft(e).category)
    .find((key) => key)
}

/** The categories used most in the recent entries first, the others in their own order. */
export function byUse(categories: Schemas['Category'][], recent: Entry[]): Schemas['Category'][] {
  const uses = new Map<string, number>()
  for (const e of recent) {
    const key = e.event && toDraft(e).category
    if (key) uses.set(key, (uses.get(key) ?? 0) + 1)
  }
  return categories.toSorted((a, b) => (uses.get(b.key) ?? 0) - (uses.get(a.key) ?? 0))
}

/** Converts a parsed receipt into EntryForm state without silently keeping a mismatched account. */
export function applyParsedDraft(
  result: Schemas['ParseResult'],
  accounts: Account[],
  current: { account: string; chosen: string },
): Partial<Draft> & Pick<Draft, 'type' | 'account'> & { chosen: string } {
  const { draft, warnings } = result
  const type = Object.hasOwn(eventForms, draft.type) ? (draft.type as EventType) : 'expense'
  const currentCurrency = accounts.find((a) => a.id === current.account)?.currency
  let account = ''
  if (draft.account_id && accepts(type, draft.account_id, accounts)) {
    account = draft.account_id
  } else if (warnings.includes('ambiguous_currency_account') || warnings.includes('unknown_account')) {
    account = ''
  } else if (accepts(type, current.account, accounts) && currentCurrency === draft.currency) {
    account = current.account
  }
  return {
    type,
    account,
    chosen: account || current.chosen,
    occurred_on: draft.occurred_on,
    description: draft.description,
    currency: draft.currency,
    amount: draft.amount_minor != null ? amountText(draft.amount_minor, draft.currency) : '',
    second: draft.second_account_id ?? '',
    second_amount: '',
    fee: '',
    refund_of: '',
    // Explicitly empty string prevents description-based auto-suggestion from guessing an uncertain category.
    category: draft.category_key ?? '',
    person: draft.counterparty_id ?? '',
    others: draft.others.map((o, i) => ({
      id: `nl-${i}`,
      person: o.counterparty_id,
      amount: amountText(o.amount_minor, draft.currency),
    })),
  }
}
