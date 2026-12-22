import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Notes } from './Notes'
import { useLedgerForm, type Patch } from './useLedger'

type Props = {
  archived: boolean
  patch: Patch
  /** What it archives, where the page has more than one such button. */
  name?: string
  /** For error texts of its own, e.g. `errors.balance_not_zero_person`. */
  context?: string
}

/** Archives or unarchives an account, a person or a category. */
export function ArchiveButton({ archived, patch, name, context }: Props) {
  const { t } = useTranslation()
  const { save, busy, message } = useLedgerForm([], context)
  const [asked, setAsked] = useState<boolean>()
  const label = t(archived ? 'accounts.unarchive' : 'accounts.archive')

  function toggle() {
    setAsked(!archived)
    void save(() => patch({ archived: !archived }))
  }

  return (
    <div className="flex flex-col gap-4">
      {/* A lost answer is no error once it is as asked. */}
      <Notes message={archived === asked ? undefined : message} />
      <Button variant="outline" aria-label={name && `${label}: ${name}`} disabled={busy} onClick={toggle}>
        {label}
      </Button>
    </div>
  )
}
