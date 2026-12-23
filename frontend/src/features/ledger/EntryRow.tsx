import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { SelectField } from '@/features/auth/SelectField'
import type { components } from '@/lib/api/schema'
import { amountOf, detailOf, titleOf } from './entryView'
import { categoriesFor } from './eventForms'
import { formatMoney } from './money'
import { categoryName } from './names'
import { Notes } from './Notes'
import { useAccounts, useCategories, useLedgerForm, usePeople, useUpdateEntry, type EntryFilter } from './useLedger'

type Entry = components['schemas']['EntryView']

/** What an entry was, with whom, and how much. */
export function EntrySummary({ entry, filter = {} }: { entry: Entry; filter?: EntryFilter }) {
  const { t, i18n } = useTranslation()
  const { data: accounts = [] } = useAccounts()
  const { data: people = [] } = usePeople()
  const { data: categories = [] } = useCategories()
  const detail = detailOf(t, entry, { accounts, people, categories })
  const { amount, signed } = amountOf(entry, accounts, filter)
  return (
    <>
      <span className="flex min-w-0 flex-col">
        <span className="wrap-anywhere">{titleOf(t, entry)}</span>
        {detail && <span className="text-sm wrap-anywhere text-muted-foreground">{detail}</span>}
        {entry.status === 'to_confirm' && <span className="text-sm font-medium">{t('entry.isToConfirm')}</span>}
      </span>
      <span className="shrink-0 tabular-nums">{formatMoney(amount, i18n.language, signed)}</span>
    </>
  )
}

/** Gives an entry its category at once. */
function CategoryPicker({ entry, onPicked }: { entry: Entry; onPicked?: () => void }) {
  const { t } = useTranslation()
  const { data: categories = [] } = useCategories()
  const update = useUpdateEntry(entry.id)
  const { save, busy, fields, message } = useLedgerForm(['category'])
  const [picked, setPicked] = useState('')

  async function pick(category: string) {
    if (!category) return
    setPicked(category)
    const { event, occurred_on, description } = entry
    const body = { ...event, category, occurred_on, description } as components['schemas']['NewEntryRequest']
    if (await save(() => update(body))) onPicked?.()
    else setPicked('')
  }

  return (
    <div className="flex flex-col gap-2 pb-3">
      <SelectField
        label={t('entry.fields.category')}
        value={picked}
        disabled={busy}
        onChange={(e) => void pick(e.target.value)}
        options={[{ value: '', label: t('entry.choose') }, ...categoriesFor({ kind: 'expense' }, categories).map((c) => ({ value: c.key, label: categoryName(t, categories, c) }))]}
        error={fields.category}
      />
      <Notes message={message} />
    </div>
  )
}

type Props = { entry: Entry; filter: EntryFilter; onPicked?: () => void }

/** One entry in a list. In the list "to confirm" its category can be picked in place. */
export function EntryRow({ entry, filter, onPicked }: Props) {
  const { t } = useTranslation()
  // A refund takes the category of its purchase, and then sends none of its own.
  const followed = entry.event?.type === 'refund' && entry.event.category == null ? entry.refund_of : undefined
  return (
    <li>
      <Link to={`/entries/${entry.id}`} className="flex items-center justify-between gap-3 py-2 hover:bg-muted">
        <EntrySummary entry={entry} filter={filter} />
      </Link>
      {filter.status === 'to_confirm' &&
        (followed ? (
          <Link to={`/entries/${followed}`} className="block pb-3 text-sm underline">{t('entry.followsPurchase')}</Link>
        ) : (
          <CategoryPicker entry={entry} onPicked={onPicked} />
        ))}
    </li>
  )
}
