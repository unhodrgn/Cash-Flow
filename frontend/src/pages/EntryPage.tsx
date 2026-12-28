import { useTranslation } from 'react-i18next'
import { Link, useParams } from 'react-router'
import { BackLink } from '@/components/ui/back-link'
import { buttonVariants } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { ConfirmDelete } from '@/components/ui/confirm-delete'
import { formatDate } from '@/features/ledger/date'
import { EntryForm, FormSkeleton } from '@/features/ledger/EntryForm'
import { EntryList } from '@/features/ledger/EntryList'
import { EntrySummary } from '@/features/ledger/EntryRow'
import { accountsOf, peopleOf, titleOf } from '@/features/ledger/entryView'
import { isPurchase } from '@/features/ledger/eventForms'
import { Notes } from '@/features/ledger/Notes'
import { useAccounts, useEntries, useEntry, useLedgerForm, usePeople, useVoidEntry } from '@/features/ledger/useLedger'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import NotFoundPage from './NotFoundPage'

type Entry = components['schemas']['EntryView']

function DeleteButton({ id }: { id: string }) {
  const { t } = useTranslation()
  const remove = useVoidEntry(id)
  const { save, busy, message } = useLedgerForm([])
  return (
    <div className="flex flex-col gap-4">
      <Notes message={message} />
      <ConfirmDelete
        label={t('entry.delete')}
        prompt={t('entry.confirmDelete')}
        confirmLabel={t('settings.confirmDeleteAction')}
        cancelLabel={t('settings.cancel')}
        variant="destructive"
        busy={busy}
        onConfirm={() => void save(remove)}
      />
    </div>
  )
}

function PurchaseLink({ id }: { id: string }) {
  const { t } = useTranslation()
  const { data: purchase } = useEntry(id)
  return purchase && <Link to={`/entries/${id}`} className="underline wrap-anywhere">{t('entry.fields.refund_of')}: {titleOf(t, purchase)}</Link>
}

/** An entry that cannot be changed here, and why. */
function ReadOnly({ entry, reason, links = [] }: { entry: Entry; reason: string; links?: { to: string; name: string }[] }) {
  const { i18n } = useTranslation()
  return (
    <>
      <p>{formatDate(entry.occurred_on, i18n.language)}</p>
      <div className="flex items-center justify-between gap-3"><EntrySummary entry={entry} /></div>
      <p role="status">{reason}</p>
      {links.map(({ to, name }) => <Link key={to} to={to} className="underline wrap-anywhere">{name}</Link>)}
    </>
  )
}

export default function EntryPage() {
  const { t } = useTranslation()
  const { id = '' } = useParams()
  const { data: entry, isError, isPending } = useEntry(id)
  const { data: accounts, isError: noAccounts } = useAccounts()
  const { data: people, isError: noPeople } = usePeople()
  const purchase = !!entry && isPurchase(entry)
  // Also for an entry that is no purchase: it may become one, and must not close its form to load them.
  const refunds = useEntries({ refund_of: id })
  // Not found loads again too, and is no reason to blink.
  if (entry === null) return <NotFoundPage />
  if ((isError && !entry) || (noAccounts && !accounts) || (noPeople && !people)) return <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
  if (isPending || !accounts || !people || !refunds.isFetched) {
    return (
      <div className="mx-auto flex w-full max-w-sm flex-col gap-2">
        <BackLink to="/entries" />
        <Card page className="w-full"><CardContent><FormSkeleton /></CardContent></Card>
      </div>
    )
  }

  const hasRefunds = !!refunds.data?.pages[0].items.length
  const own = accountsOf(entry, accounts)
  const archived = [
    ...own.filter((a) => a.archived).map((a) => ({ to: `/accounts/${a.id}`, name: a.name })),
    ...people.filter((p) => p.archived && peopleOf(entry).includes(p.id)).map((p) => ({ to: `/people/${p.id}`, name: p.name })),
  ]

  function content(entry: Entry) {
    if (entry.status === 'void') return <ReadOnly entry={entry} reason={t('errors.entry_void')} />
    if (!entry.event) return <ReadOnly entry={entry} reason={t('errors.account_opening')} links={own.map((a) => ({ to: `/accounts/${a.id}`, name: a.name }))} />
    if (archived.length > 0) return <ReadOnly entry={entry} reason={t('errors.archived')} links={archived} />
    return (
      <>
        {/* An opening balance stays one, and a purchase with refunds keeps its type (decision 0005, 1). */}
        <EntryForm entry={entry} keepsType={hasRefunds || entry.type === 'opening_balance'} />
        {purchase && <Link to={`/entries/new?type=refund&refund_of=${id}`} className={cn(buttonVariants({ variant: 'outline' }))}>{t('entry.recordRefund')}</Link>}
        <DeleteButton id={id} />
      </>
    )
  }

  return (
    <div className="mx-auto flex w-full max-w-sm flex-col gap-2">
      <BackLink to="/entries" />
      <Card page key={id} className="w-full">
        <CardHeader>
          <h1 className="text-2xl font-bold tracking-tight wrap-anywhere">{titleOf(t, entry)}</h1>
          {isError && <p role="alert" className="text-sm text-destructive">{t('errors.stale')}</p>}
        </CardHeader>
        <CardContent className="flex flex-col gap-6">
          {entry.refund_of && <PurchaseLink id={entry.refund_of} />}
          {content(entry)}
          {hasRefunds && (
            <section aria-labelledby="refunds">
              <h2 id="refunds" className="text-lg font-semibold">{t('entry.refunds')}</h2>
              <EntryList filter={{ refund_of: id }} quiet={isError} />
            </section>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
