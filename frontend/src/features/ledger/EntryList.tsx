import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { ListSkeleton } from '@/components/ui/skeleton'
import { formatDate } from './date'
import { EntryRow } from './EntryRow'
import { useAccounts, useCategories, useEntries, usePeople, type EntryFilter } from './useLedger'

type Props = {
  filter?: EntryFilter
  /** Shows only the first ones. */
  limit?: number
  /** The page itself tells that a load failed. */
  quiet?: boolean
  /** A row that got its category leaves the list "to confirm", and takes the focus with it. */
  onFocusLost?: () => void
}

/** Entries by date, newest first. */
export function EntryList({ filter = {}, limit, quiet, onFocusLost }: Props) {
  const { t, i18n } = useTranslation()
  const { data, isError, isLoading, hasNextPage, isFetchingNextPage, fetchNextPage } = useEntries(filter)
  // A row needs them for its names and for the sign of its amount.
  const names = [useAccounts(), usePeople(), useCategories()]
  if (names.some((q) => q.isPending) || isLoading) return quiet ? null : <ListSkeleton rows={limit ?? 4} />
  const isLoaded = data && names.every((q) => q.data)
  const entries = (isLoaded ? data : undefined)?.pages.flatMap((page) => page.items).slice(0, limit) ?? []
  const dates = [...new Set(entries.map((e) => e.occurred_on))]
  return (
    <div className="flex flex-col gap-4">
      {(isError || (!isLoaded && !isLoading)) && !quiet && <p role="alert" className="text-sm text-destructive">{t(isLoaded ? 'errors.stale' : 'errors.unknown')}</p>}
      {isLoaded && entries.length === 0 && <p className="text-muted-foreground">{t('entry.empty')}</p>}
      {dates.map((date) => (
        <section key={date}>
          <h3 className="text-sm font-medium text-muted-foreground">{formatDate(date, i18n.language)}</h3>
          <ul className={filter.status === 'to_confirm' ? 'divide-y' : undefined}>
            {entries.filter((e) => e.occurred_on === date).map((e) => <EntryRow key={e.id} entry={e} filter={filter} onFocusLost={onFocusLost} />)}
          </ul>
        </section>
      ))}
      {isLoaded && hasNextPage && !limit && (
        <Button variant="outline" disabled={isFetchingNextPage} onClick={() => void fetchNextPage()}>{t('entry.loadMore')}</Button>
      )}
    </div>
  )
}
