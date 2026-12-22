import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { ListHeader } from '@/features/ledger/ListHeader'
import { Notes } from '@/features/ledger/Notes'
import { PersonBalances } from '@/features/ledger/PersonBalances'
import { useLedgerForm, usePeople } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'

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
      <Button type="submit" disabled={busy}>{t('settings.save')}</Button>
    </form>
  )
}

function PersonList({ people }: { people: Person[] }) {
  return (
    <ul className="divide-y">
      {people.map((p) => (
        <li key={p.id}>
          <Link to={`/people/${p.id}`} className="flex flex-col py-2 hover:bg-muted">
            <span className="wrap-anywhere">{p.name}</span>
            <span className="flex flex-col text-sm">
              <PersonBalances balances={p.balances} />
            </span>
          </Link>
        </li>
      ))}
    </ul>
  )
}

export default function PeoplePage() {
  const { t } = useTranslation()
  const { data: people, isError } = usePeople()
  const archived = people?.filter((p) => p.archived) ?? []

  return (
    <div className="flex flex-col gap-6">
      <ListHeader title={t('people.title')} add={t('people.add')} Form={PersonForm} />
      {isError && <p role="alert" className="text-sm text-destructive">{t(people ? 'errors.stale' : 'errors.unknown')}</p>}
      <PersonList people={people?.filter((p) => !p.archived) ?? []} />
      {archived.length > 0 && (
        <details>
          <summary className="cursor-pointer font-medium">{t('accounts.archived')}</summary>
          <PersonList people={archived} />
        </details>
      )}
    </div>
  )
}
