import { Search, SlidersHorizontal, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useSearchParams } from 'react-router'
import { Button, buttonVariants } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { formatRange, isDate } from '@/features/ledger/date'
import { EntryList } from '@/features/ledger/EntryList'
import { formatMoney } from '@/features/ledger/money'
import { categoryName } from '@/features/ledger/names'
import { useAccounts, useCategories, useToConfirm, type EntryFilter } from '@/features/ledger/useLedger'
import { useBills } from '@/features/planning/usePlanning'
import { isCashRow } from '@/features/reports/cashRows'
import { currencies } from '@/i18n/options'
import { cn } from '@/lib/utils'

/** The figure of a report whose entries the address asks for. */
function figureOf(params: URLSearchParams) {
  const { cash_row, category, currency, from = '', to = '' }: Record<string, string | undefined> = Object.fromEntries(params)
  const row = isCashRow(cash_row) ? cash_row : undefined
  if ((!row && !category) || !currency || !isDate(from) || !isDate(to)) return undefined
  return { cash_row: row, category, currency, from, to }
}

/** Active bills overdue or due soon. */
function UpcomingBills() {
  const { t, i18n } = useTranslation()
  const { data } = useBills()
  const upcoming = data?.filter((b) => b.active && (b.due_state === 'overdue' || b.due_state === 'due_today' || b.due_state === 'due_soon')).slice(0, 3) ?? []
  if (upcoming.length === 0) return null
  return (
    <section aria-labelledby="upcoming-bills" className="rounded-xl bg-muted px-4 pt-1 pb-3">
      <div className="flex items-center justify-between gap-2">
        <h2 id="upcoming-bills" className="text-sm font-semibold">{t('bills.upcomingTitle')}</h2>
        <Link to="/bills" className="inline-flex min-h-11 items-center text-sm underline">{t('bills.manageAll')}</Link>
      </div>
      <ul className="text-sm">
        {upcoming.map((bill) => (
          <li key={bill.id} className="flex items-center justify-between gap-2 py-1.5">
            <span className="min-w-0 wrap-anywhere">
              {bill.name} · {t(`bills.dueStates.${bill.due_state}`)}
            </span>
            <span className="shrink-0 font-semibold tabular-nums">{formatMoney(bill.amount, i18n.language)}</span>
          </li>
        ))}
      </ul>
    </section>
  )
}

/** All entries, those to confirm or those behind a figure; the address keeps which. */
export default function EntriesPage() {
  const { t, i18n } = useTranslation()
  const [params, setParams] = useSearchParams()
  const { data: categories = [] } = useCategories()
  const { data: accounts = [] } = useAccounts()
  const { data: toConfirm } = useToConfirm()
  const heading = useRef<HTMLHeadingElement>(null)
  const figure = figureOf(params)
  const status = !figure && params.get('status') === 'to_confirm' ? 'to_confirm' : undefined

  const urlQ = (!figure && params.get('q')?.trim()) || ''
  const urlAccountId = (!figure && params.get('account_id')) || ''
  const urlCurrency = (!figure && params.get('currency')) || ''
  const rawFrom = (!figure && params.get('from')) || ''
  const rawTo = (!figure && params.get('to')) || ''
  const urlFrom = isDate(rawFrom) ? rawFrom : ''
  const urlTo = isDate(rawTo) ? rawTo : ''
  const dateRangeInvalid = Boolean(urlFrom && urlTo && urlFrom > urlTo)

  const [searchInput, setSearchInput] = useState(urlQ)
  const [syncedQ, setSyncedQ] = useState(urlQ)
  if (syncedQ !== urlQ) {
    setSyncedQ(urlQ)
    setSearchInput(urlQ)
  }

  const [filtersOpen, setFiltersOpen] = useState(
    () => Boolean(urlAccountId || urlCurrency || urlFrom || urlTo),
  )

  function updateParam(patch: Record<string, string | undefined>) {
    setParams(
      (prev) => {
        const next = new URLSearchParams(prev)
        for (const [k, v] of Object.entries(patch)) {
          const trimmed = v?.trim()
          if (trimmed) next.set(k, trimmed)
          else next.delete(k)
        }
        return next
      },
      { replace: true },
    )
  }

  useEffect(() => {
    if (figure) return
    const trimmed = searchInput.trim()
    if (trimmed === urlQ) return
    const timer = window.setTimeout(() => {
      setSyncedQ(trimmed)
      setParams(
        (prev) => {
          const next = new URLSearchParams(prev)
          if (trimmed) next.set('q', trimmed)
          else next.delete('q')
          return next
        },
        { replace: true },
      )
    }, 250)
    return () => window.clearTimeout(timer)
  }, [searchInput, urlQ, figure, setParams])

  function applySearchNow(value: string) {
    const trimmed = value.trim()
    setSearchInput(value)
    setSyncedQ(trimmed)
    updateParam({ q: trimmed || undefined })
  }

  function clearAllFilters() {
    setSearchInput('')
    setSyncedQ('')
    updateParam({
      q: undefined,
      account_id: undefined,
      currency: undefined,
      from: undefined,
      to: undefined,
    })
  }

  const filter: EntryFilter | undefined = figure ?? {
    ...(status && { status }),
    ...(urlQ && { q: urlQ }),
    ...(urlAccountId && { account_id: urlAccountId }),
    ...(urlCurrency && { currency: urlCurrency }),
    ...(!dateRangeInvalid && urlFrom && { from: urlFrom }),
    ...(!dateRangeInvalid && urlTo && { to: urlTo }),
  }

  const activeAdvancedCount = [urlAccountId, urlCurrency, urlFrom, urlTo].filter(Boolean).length
  const hasAnyFilter = Boolean(urlQ || activeAdvancedCount > 0)

  const accountOptions = accounts
    .filter((a) => !a.archived || a.id === urlAccountId)
    .map((a) => ({
      value: a.id,
      label: `${a.name} (${a.currency}${a.archived ? ` · ${t('accounts.archived')}` : ''})`,
    }))

  const category = categories.find((c) => c.key === figure?.category)
  const title = figure && [
    figure.cash_row && t(`reports.rows.${figure.cash_row}`),
    category && categoryName(t, categories, category),
    figure.currency,
    formatRange(figure.from, figure.to, i18n.language),
  ].filter((part) => part).join(' · ')

  function tabHref(targetStatus?: 'to_confirm') {
    const next = new URLSearchParams()
    if (targetStatus) next.set('status', targetStatus)
    if (urlQ) next.set('q', urlQ)
    if (urlAccountId) next.set('account_id', urlAccountId)
    if (urlCurrency) next.set('currency', urlCurrency)
    if (urlFrom) next.set('from', urlFrom)
    if (urlTo) next.set('to', urlTo)
    const qs = next.toString()
    return qs ? `/entries?${qs}` : '/entries'
  }

  const tab = (to: string, label: string, current: boolean) => (
    <Link to={to} aria-current={current ? 'page' : undefined} className={cn(buttonVariants({ variant: current ? 'default' : 'outline', size: 'sm' }), 'rounded-full px-4')}>{label}</Link>
  )

  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <div className="flex items-center justify-between gap-2">
        <h1 ref={heading} tabIndex={-1} className="text-2xl font-bold tracking-tight wrap-anywhere">{title ?? t('entry.list')}</h1>
        {!figure && <Link to="/entries/new" className={buttonVariants({ size: 'sm' })}>{t('entry.title')}</Link>}
      </div>
      {figure ? (
        <Link to="/entries" className="inline-flex min-h-11 items-center self-start underline">{t('entry.allEntries')}</Link>
      ) : (
        <>
          <UpcomingBills />
          <div className="flex gap-2">
            {tab(tabHref(), t('entry.all'), !status)}
            {tab(tabHref('to_confirm'), [t('entry.isToConfirm'), toConfirm?.count].filter(Boolean).join(' · '), !!status)}
          </div>
          <div className="flex flex-col gap-3">
            <div className="flex gap-2">
              <div className="relative min-w-0 flex-1">
                <Search aria-hidden className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
                <Input
                  type="search"
                  aria-label={t('entry.searchLabel')}
                  placeholder={t('entry.searchPlaceholder')}
                  value={searchInput}
                  onChange={(e) => setSearchInput(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault()
                      applySearchNow(searchInput)
                    }
                  }}
                  className="pr-9 pl-9"
                />
                {searchInput && (
                  <button
                    type="button"
                    aria-label={t('entry.clearSearch')}
                    onClick={() => applySearchNow('')}
                    className="press absolute top-1/2 right-2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground"
                  >
                    <X aria-hidden className="size-4" />
                  </button>
                )}
              </div>
              <Button
                type="button"
                variant={filtersOpen || activeAdvancedCount > 0 ? 'secondary' : 'outline'}
                aria-expanded={filtersOpen}
                onClick={() => setFiltersOpen((v) => !v)}
                className="gap-1.5"
              >
                <SlidersHorizontal aria-hidden className="size-4" />
                <span>{t('entry.filters')}</span>
                {activeAdvancedCount > 0 && (
                  <span className="rounded-full bg-primary px-1.5 py-0.5 text-xs leading-none text-primary-foreground">
                    {activeAdvancedCount}
                  </span>
                )}
              </Button>
            </div>

            {filtersOpen && (
              <div className="flex flex-col gap-3 rounded-xl bg-muted/40 p-3 shadow-soft">
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <SelectField
                    label={t('entry.fields.account')}
                    value={urlAccountId}
                    onChange={(e) => updateParam({ account_id: e.target.value || undefined })}
                    options={[
                      { value: '', label: t('entry.allAccounts') },
                      ...accountOptions,
                    ]}
                  />
                  <SelectField
                    label={t('accounts.currency')}
                    value={urlCurrency}
                    onChange={(e) => updateParam({ currency: e.target.value || undefined })}
                    options={[
                      { value: '', label: t('entry.allCurrencies') },
                      ...currencies.map((c) => ({ value: c, label: c })),
                    ]}
                  />
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <Field
                    label={t('entry.dateFrom')}
                    type="date"
                    value={urlFrom}
                    onChange={(e) => updateParam({ from: e.target.value || undefined })}
                  />
                  <Field
                    label={t('entry.dateTo')}
                    type="date"
                    value={urlTo}
                    onChange={(e) => updateParam({ to: e.target.value || undefined })}
                  />
                </div>
                {dateRangeInvalid && (
                  <p role="alert" className="text-sm text-destructive">{t('entry.dateRangeInvalid')}</p>
                )}
                {hasAnyFilter && (
                  <Button type="button" variant="ghost" size="sm" className="self-start" onClick={clearAllFilters}>
                    {t('entry.clearFilters')}
                  </Button>
                )}
              </div>
            )}
          </div>
          {status && !!toConfirm?.count && <p className="font-medium tabular-nums">{toConfirm.amounts.map((m) => formatMoney(m, i18n.language)).join(' · ')}</p>}
        </>
      )}
      {!dateRangeInvalid && <EntryList key={figure ? params.toString() : status ?? 'all'} filter={filter} onFocusLost={() => heading.current?.focus({ preventScroll: true })} />}
    </div>
  )
}
