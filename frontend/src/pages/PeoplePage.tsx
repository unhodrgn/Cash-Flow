import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Button, buttonVariants } from '@/components/ui/button'
import { ListSkeleton } from '@/components/ui/skeleton'
import { Field } from '@/features/auth/Field'
import { ListHeader } from '@/features/ledger/ListHeader'
import { Notes } from '@/features/ledger/Notes'
import { PersonBalances } from '@/features/ledger/PersonBalances'
import { useLedgerForm, usePeople } from '@/features/ledger/useLedger'
import { useSplits } from '@/features/splits/useSplits'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'

type Person = components['schemas']['Counterparty']

function PersonForm({ onSaved }: { onSaved: () => void }) {
  const { t } = useTranslation()
  const [name, setName] = useState('')
  const { save, busy, fields, message } = useLedgerForm(['name'])

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    if (await save(() => api.POST('/api/v1/counterparties', { body: { name } }))) onSaved()
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <Field label={t('people.name')} autoComplete="off" required maxLength={50} value={name} onChange={(e) => setName(e.target.value)} error={fields.name} />
      <Notes message={message} />
      <Button type="submit" size="lg" disabled={busy}>{t('settings.save')}</Button>
    </form>
  )
}

function PersonList({ people }: { people: Person[] }) {
  const { t } = useTranslation()
  return (
    <ul>
      {people.map((p) => (
        <li key={p.id}>
          <Link to={`/people/${p.id}`} className="press -mx-2 flex items-center gap-3 rounded-lg px-2 py-2.5 hover:bg-muted">
            <span aria-hidden className="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary font-semibold text-secondary-foreground">{[...p.name][0]}</span>
            <span className="flex min-w-0 flex-col">
              <span className="flex flex-wrap items-center gap-2">
                <span className="font-medium wrap-anywhere">{p.name}</span>
                {p.linked_display_name && (
                  <span className="rounded-full bg-muted px-2 py-0.5 text-xs text-muted-foreground">
                    {t('people.linkedWith', { name: p.linked_display_name })}
                  </span>
                )}
              </span>
              <span className="flex flex-col text-sm">
                <PersonBalances balances={p.balances} />
              </span>
            </span>
          </Link>
        </li>
      ))}
    </ul>
  )
}

export default function PeoplePage() {
  const { t } = useTranslation()
  const { data: people, isPending, isError } = usePeople()
  const splits = useSplits()
  const pendingCount = splits.data?.pending_count ?? 0
  const archived = people?.filter((p) => p.archived) ?? []

  return (
    <div className="flex flex-col gap-6">
      <ListHeader title={t('people.title')} add={t('people.add')} Form={PersonForm} />
      <div className="flex flex-wrap gap-2">
        <Link to="/splits" className={cn(buttonVariants({ variant: 'outline', size: 'sm' }), 'gap-1.5')}>
          <span>{t('people.sharedSplits')}</span>
          {pendingCount > 0 && (
            <span
              data-testid="splits-pending-badge"
              className="rounded-full bg-primary px-1.5 py-0.5 text-xs text-primary-foreground"
            >
              {pendingCount}
            </span>
          )}
        </Link>
        <Link to="/people/link" className={cn(buttonVariants({ variant: 'outline', size: 'sm' }))}>
          {t('people.linkCodePage')}
        </Link>
      </div>
      {isError && <p role="alert" className="text-sm text-destructive">{t(people ? 'errors.stale' : 'errors.unknown')}</p>}
      {isPending && !people ? (
        <ListSkeleton rows={4} />
      ) : (
        <PersonList people={people?.filter((p) => !p.archived) ?? []} />
      )}
      {archived.length > 0 && (
        <details>
          <summary className="font-medium">{t('accounts.archived')}</summary>
          <PersonList people={archived} />
        </details>
      )}
    </div>
  )
}
