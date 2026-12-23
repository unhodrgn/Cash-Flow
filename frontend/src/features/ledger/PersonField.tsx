import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import type { components } from '@/lib/api/schema'
import { Notes } from './Notes'
import { useCreatePerson, useLedgerForm } from './useLedger'

type Props = {
  label: string
  value: string
  onChange: (id: string) => void
  people: components['schemas']['Counterparty'][]
  /** What else can be chosen, before the people. */
  loans?: { value: string; label: string }[]
  error?: string
}

/** Chooses a person; one who is missing is added in place. */
export function PersonField({ label, value, onChange, people, loans = [], error }: Props) {
  const { t } = useTranslation()
  const [adding, setAdding] = useState(false)
  const [name, setName] = useState('')
  const create = useCreatePerson()
  const { save, reject, busy, fields, message } = useLedgerForm(['name'])

  function choose(id: string) {
    setAdding(id === 'new')
    onChange(id === 'new' ? '' : id)
  }

  async function add() {
    if (busy) return
    if (!name.trim()) return reject({ name: 'required' })
    const person = await save(() => create({ name }))
    if (!person) return
    setName('')
    choose(person.id)
  }

  return (
    <>
      <SelectField
        label={label}
        value={adding ? 'new' : value}
        onChange={(e) => choose(e.target.value)}
        options={[
          { value: '', label: t('entry.choose') },
          ...loans,
          ...people.filter((p) => !p.archived).map((p) => ({ value: p.id, label: p.name })),
          { value: 'new', label: `+ ${t('people.add')}` },
        ]}
        error={error}
      />
      {adding && (
        // Not a form: it stands inside the entry's.
        <div className="flex flex-col gap-4 border-l-2 pl-3">
          <Field
            label={t('people.name')}
            autoComplete="off"
            maxLength={50}
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              // 229: Safari ends the composition before it sends the Enter that did so.
              if (e.key !== 'Enter' || e.nativeEvent.isComposing || e.keyCode === 229) return
              e.preventDefault() // would save the entry
              void add()
            }}
            error={fields.name}
          />
          <Notes message={message} />
          <Button variant="outline" disabled={busy} onClick={() => void add()}>{t('people.add')}</Button>
        </div>
      )}
    </>
  )
}
