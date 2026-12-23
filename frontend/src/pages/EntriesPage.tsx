import { useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useSearchParams } from 'react-router'
import { buttonVariants } from '@/components/ui/button'
import { EntryList } from '@/features/ledger/EntryList'
import { cn } from '@/lib/utils'

/** All entries, or those to confirm; the address keeps which. */
export default function EntriesPage() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  const status = params.get('status') === 'to_confirm' ? 'to_confirm' : undefined
  const heading = useRef<HTMLHeadingElement>(null)
  const tab = (to: string, label: string, current: boolean) => (
    <Link to={to} aria-current={current ? 'page' : undefined} className={cn(buttonVariants({ variant: current ? 'default' : 'outline' }))}>{label}</Link>
  )
  // The row leaves the list, and takes the focus with it.
  function onPicked() {
    if (document.activeElement === document.body) heading.current?.focus({ preventScroll: true })
  }
  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <h1 ref={heading} tabIndex={-1} className="text-xl font-semibold">{t('entry.list')}</h1>
      <div className="flex gap-2">
        {tab('/entries', t('entry.all'), !status)}
        {tab('/entries?status=to_confirm', t('entry.isToConfirm'), !!status)}
      </div>
      <EntryList key={status} filter={status && { status }} onPicked={onPicked} />
    </div>
  )
}
