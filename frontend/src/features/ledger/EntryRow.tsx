import { createElement, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { SelectField } from '@/features/auth/SelectField'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import { iconOfEntry } from './categoryIcons'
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
        <span className="font-medium wrap-anywhere">{titleOf(t, entry)}</span>
        {detail && <span className="text-sm wrap-anywhere text-muted-foreground">{detail}</span>}
        {entry.status === 'to_confirm' && <span className="text-sm font-medium">{t('entry.isToConfirm')}</span>}
      </span>
      <span className={cn('shrink-0 font-semibold tabular-nums', entry.type === 'income' && 'text-primary-text')}>{formatMoney(amount, i18n.language, signed)}</span>
    </>
  )
}

/** Gives an entry its category. Not at once: on a closed select each arrow key is a change. */
function CategoryPicker({ entry, onFocusLost }: { entry: Entry; onFocusLost?: () => void }) {
  const { t } = useTranslation()
  const { data: categories = [] } = useCategories()
  const update = useUpdateEntry(entry.id)
  const { save, busy, fields, message } = useLedgerForm(['category'])
  const box = useRef<HTMLDivElement>(null)
  const [picked, setPicked] = useState('')

  async function pick() {
    const { event, occurred_on, description } = entry
    const body = { ...event, category: picked, occurred_on, description } as components['schemas']['NewEntryRequest']
    if (!(await save(() => update(body)))) return
    // Not when the user went on to something else meanwhile. The row may still be there.
    const focused = document.activeElement
    if (focused === document.body || box.current?.contains(focused)) onFocusLost?.()
  }

  return (
    <div ref={box} className="flex flex-col gap-2 pb-3">
      <SelectField
        label={t('entry.fields.category')}
        value={picked}
        disabled={busy}
        onChange={(e) => setPicked(e.target.value)}
        options={[{ value: '', label: t('entry.choose') }, ...categoriesFor({ kind: 'expense' }, categories).map((c) => ({ value: c.key, label: categoryName(t, categories, c) }))]}
        error={fields.category}
      />
      <Notes message={message} />
      {picked && <Button disabled={busy} onClick={() => void pick()}>{t('settings.save')}</Button>}
    </div>
  )
}

type Props = { entry: Entry; filter: EntryFilter; onFocusLost?: () => void }

/** One entry in a list. In the list "to confirm" its category can be picked in place. */
export function EntryRow({ entry, filter, onFocusLost }: Props) {
  const { t } = useTranslation()
  // A refund takes the category of its purchase, and then sends none of its own.
  const followed = entry.event?.type === 'refund' && entry.event.category == null ? entry.refund_of : undefined
  return (
    <li>
      <Link to={`/entries/${entry.id}`} className="press -mx-2 flex items-center gap-3 rounded-lg px-2 py-2.5 hover:bg-muted">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-primary-soft text-accent-foreground">{createElement(iconOfEntry(entry), { 'aria-hidden': true, className: 'size-5' })}</span>
        <span className="flex min-w-0 flex-1 items-center justify-between gap-3"><EntrySummary entry={entry} filter={filter} /></span>
      </Link>
      {filter.status === 'to_confirm' &&
        (followed ? (
          <Link to={`/entries/${followed}`} className="block pb-3 text-sm underline">{t('entry.followsPurchase')}</Link>
        ) : (
          <CategoryPicker entry={entry} onFocusLost={onFocusLost} />
        ))}
    </li>
  )
}
