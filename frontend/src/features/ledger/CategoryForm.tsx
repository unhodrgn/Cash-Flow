import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { categoryKinds, systemCategories } from '@/i18n/options'
import { api } from '@/lib/api/client'
import { ownCategoryName } from './names'
import { Notes } from './Notes'
import { useCategories, useLedgerForm } from './useLedger'

/** Adds a category; an expense can go under a top-level one. */
export function CategoryForm({ onSaved }: { onSaved: () => void }) {
  const { t } = useTranslation()
  const { data: categories = [] } = useCategories()
  const [kind, setKind] = useState('expense')
  const [name, setName] = useState('')
  const [parent, setParent] = useState('')
  const { save, busy, fields, message } = useLedgerForm(['kind', 'name', 'parent_key'])
  const parents = categories.filter((c) => kind === 'expense' && c.kind === kind && !c.archived && !c.parent_key && !systemCategories.includes(c.key))
  // Not one that has left the list since it was chosen.
  const parent_key = parents.find((c) => c.key === parent)?.key

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    if (await save(() => api.POST('/api/v1/categories', { body: { kind, name, parent_key } }))) onSaved()
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <SelectField label={t('accounts.kind')} value={kind} onChange={(e) => setKind(e.target.value)} options={categoryKinds.map((k) => ({ value: k, label: t(`categoriesPage.${k}`) }))} error={fields.kind} />
      <Field label={t('accounts.name')} autoComplete="off" required maxLength={50} value={name} onChange={(e) => setName(e.target.value)} error={fields.name} />
      {kind === 'expense' && (
        <SelectField label={t('categoriesPage.parent')} value={parent_key ?? ''} onChange={(e) => setParent(e.target.value)} options={[{ value: '', label: t('categoriesPage.noParent') }, ...parents.map((c) => ({ value: c.key, label: ownCategoryName(t, c) }))]} error={fields.parent_key} />
      )}
      <Notes message={message} />
      <Button type="submit" size="lg" disabled={busy}>{t('settings.save')}</Button>
    </form>
  )
}
