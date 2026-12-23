import type { TFunction } from 'i18next'
import { debtKinds } from '@/i18n/options'
import type { components } from '@/lib/api/schema'
import { mainAmount, toDraft, type EventType } from './eventForms'
import type { Money } from './money'
import { accountName, categoryName } from './names'

type Schemas = components['schemas']
type Entry = Schemas['EntryView']
type Account = Schemas['AccountView']

/** What the user called the entry, else its type. */
export const titleOf = (t: TFunction, entry: Entry) => entry.description.trim() || t(`entry.types.${entry.event ? toDraft(entry).type : entry.type}`)

/** Everybody the entry is with. */
export function peopleOf({ event }: Entry): string[] {
  if (!event) return []
  const { paid_by, forgiven, counterparty_id, others } = event as { [name in 'paid_by' | 'forgiven' | 'counterparty_id']?: string | null } & { others?: Schemas['OtherShare'][] | null }
  return [paid_by, forgiven, counterparty_id, ...(others ?? []).map((o) => o.counterparty_id)].filter((id) => id != null)
}

/** The user's own accounts in the entry, those that money leaves first. */
export function accountsOf(entry: Entry, accounts: Account[]): Account[] {
  const lines = [...entry.postings].sort((a, b) => a.amount.amount_minor - b.amount.amount_minor)
  return [...new Set(lines.map((p) => accounts.find((a) => a.id === p.account_id)).filter((a) => a !== undefined))]
}

type Names = { accounts: Account[]; people: Schemas['Counterparty'][]; categories: Schemas['Category'][] }

/** The category and the people of an entry, else its accounts. */
export function detailOf(t: TFunction, entry: Entry, { accounts, people, categories }: Names): string {
  const { event } = entry
  // The category of a linked refund is only on its posting. A fee is not what a transfer is about.
  const spent = event && ['income', 'expense', 'shared_expense', 'refund'].includes(event.type)
  const key = spent ? entry.postings.find((p) => p.category_key)?.category_key : undefined
  const category = categories.find((c) => c.key === key && key !== 'uncategorised')
  const names = [category && categoryName(t, categories, category), ...peopleOf(entry).map((id) => people.find((p) => p.id === id)?.name)].filter((name) => name)
  return names.join(' · ') || (spent ? '' : accountsOf(entry, accounts).map((a) => accountName(accounts, a.id)).join(' → '))
}

const arriving: EventType[] = ['income', 'collect', 'borrow', 'refund']
const leaving: EventType[] = ['expense', 'shared_expense', 'pay_for', 'lend', 'repay', 'card_fee']

const times = ({ amount_minor, currency }: Money, sign: number): Money => ({ amount_minor: amount_minor * sign, currency })

/** How the entry changes the net balance with a person: up when they owe more. */
function changeWith(person: string, event: NonNullable<Entry['event']>): Money {
  const amount = mainAmount(event)
  if (event.type === 'shared_expense' || event.type === 'refund') {
    const parts = (event.others ?? []).filter((o) => o.counterparty_id === person)
    return times({ ...amount, amount_minor: parts.reduce((sum, o) => sum + o.amount.amount_minor, 0) }, event.type === 'refund' ? -1 : 1)
  }
  if (event.type === 'opening_balance') return times(amount, event.direction === 'owed_to_me' ? 1 : -1)
  return times(amount, ['lend', 'pay_for', 'repay'].includes(event.type) ? 1 : -1)
}

/**
 * The amount of an entry in a list. Behind a figure of a report it is the part that the figure counts. On the page of an account or a person it is the change of the balance shown
 * there. Elsewhere it has the sign of the user's money, and none when it stays between their own accounts.
 */
export function amountOf(entry: Entry, accounts: Account[], { account_id, counterparty_id, cash_row }: { account_id?: string; counterparty_id?: string; cash_row?: string }): { amount: Money; signed: boolean } {
  if (entry.counted) return { amount: entry.counted, signed: !!cash_row }
  const { event, postings } = entry
  // An own account's opening balance has no event.
  const own = accounts.find((a) => (account_id ? a.id === account_id : !event && postings.some((p) => p.account_id === a.id)))
  if (own) {
    const amount_minor = postings.filter((p) => p.account_id === own.id).reduce((sum, p) => sum + p.amount.amount_minor, 0)
    return { amount: times({ amount_minor, currency: own.currency }, debtKinds.includes(own.kind) ? -1 : 1), signed: true }
  }
  if (!event) return { amount: postings[0].amount, signed: false }
  if (counterparty_id) return { amount: changeWith(counterparty_id, event), signed: true }
  if (event.type === 'opening_balance') return { amount: changeWith(event.counterparty_id, event), signed: true }
  const signed = event.type === 'adjustment' || arriving.includes(event.type) || leaving.includes(event.type)
  return { amount: times(mainAmount(event), leaving.includes(event.type) ? -1 : 1), signed }
}
