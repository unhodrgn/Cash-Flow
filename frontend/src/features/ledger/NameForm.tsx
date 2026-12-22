import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { Notes } from './Notes'
import { useLedgerForm, type Patch } from './useLedger'

/** Renames an account, a person or a category. */
export function NameForm({ name, patch, label, hint }: { name: string; patch: Patch; label?: string; hint?: string }) {
  const { t } = useTranslation()
  const [typed, setTyped] = useState<string>()
  const value = typed ?? name
  const unchanged = value.trim() === name
  const [saved, setSaved] = useState(false)
  const { save, busy, fields, message } = useLedgerForm(['name'])

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setSaved(false)
    if (!(await save(() => patch({ name: value })))) return
    setTyped((now) => (now === value ? undefined : now)) // keeps what was typed meanwhile
    setSaved(true)
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <Field label={label ?? t('accounts.name')} autoComplete="off" required maxLength={50} value={value} onChange={(e) => setTyped(e.target.value)} hint={hint} error={unchanged ? undefined : fields.name} />
      {/* A lost answer is no error once the name is as asked. */}
      <Notes message={unchanged ? undefined : message} notice={saved ? t('settings.saved') : undefined} />
      <Button type="submit" variant="outline" disabled={busy || unchanged}>{t('accounts.rename')}</Button>
    </form>
  )
}
