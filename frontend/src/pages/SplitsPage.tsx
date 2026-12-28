import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { BackLink } from '@/components/ui/back-link'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { ListSkeleton } from '@/components/ui/skeleton'
import { SelectField } from '@/features/auth/SelectField'
import { formatDate } from '@/features/ledger/date'
import { categoriesFor } from '@/features/ledger/eventForms'
import { formatMoney } from '@/features/ledger/money'
import { categoryName } from '@/features/ledger/names'
import { Notes } from '@/features/ledger/Notes'
import { useAccounts, useCategories, useRefreshLedger } from '@/features/ledger/useLedger'
import { acceptSplit, applyVoidSplit, declineSplit, useSplits } from '@/features/splits/useSplits'
import { assetKinds } from '@/i18n/options'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']
type Proposal = Schemas['SplitProposalView']

const ACTIONABLE = new Set<Proposal['status']>(['pending', 'sender_updated', 'sender_voided'])

function IncomingCard({
  proposal: p,
  accounts,
  categories,
  onDone,
}: {
  proposal: Proposal
  accounts: Schemas['AccountView'][]
  categories: Schemas['Category'][]
  onDone: () => Promise<void>
}) {
  const { t, i18n } = useTranslation()
  const [category, setCategory] = useState('')
  const [accountId, setAccountId] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()

  const expenseCats = categoriesFor({ kind: 'expense' }, categories)
  const matchingAccounts = accounts.filter(
    (a) => !a.archived && assetKinds.includes(a.kind) && a.currency === p.amount.currency,
  )

  async function run(action: () => Promise<{ data?: unknown; error?: unknown }>) {
    setBusy(true)
    setError(undefined)
    try {
      const { data, error: err } = await action()
      if (!data) {
        const fields = errorFields(err)
        const fieldMsg = Object.values(fields)[0]
        setError(fieldMsg ? t(`fieldErrors.${fieldMsg}`, { defaultValue: t(errorKey(err)) }) : t(errorKey(err)))
        return
      }
      await onDone()
    } catch {
      setError(t('errors.unknown'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card>
      <CardHeader className="pb-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{p.peer_display_name}</span>
            <span className="rounded-full bg-muted px-2 py-0.5 text-xs">
              {t(`splits.kinds.${p.proposed_kind}`)}
            </span>
            <span className="rounded-full border px-2 py-0.5 text-xs text-muted-foreground">
              {t(`splits.statuses.${p.status}`)}
            </span>
          </div>
          <span className="font-semibold tabular-nums">{formatMoney(p.amount, i18n.language)}</span>
        </div>
        <p className="text-sm text-muted-foreground">
          {formatDate(p.occurred_on, i18n.language)}
          {p.description ? ` · ${p.description}` : ''}
        </p>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {(p.status === 'pending' || p.status === 'sender_updated') &&
          p.proposed_kind === 'expense_paid_by_friend' && (
            <SelectField
              label={t('entry.fields.category')}
              value={category}
              onChange={(e) => setCategory(e.target.value)}
              options={[
                { value: '', label: t(p.status === 'sender_updated' ? 'splits.keepCategory' : 'entry.toConfirm') },
                ...expenseCats.map((c) => ({ value: c.key, label: categoryName(t, categories, c) })),
              ]}
            />
          )}

        {(p.status === 'pending' || p.status === 'sender_updated') && p.needs_account_pick && (
          <SelectField
            label={t('entry.fields.account')}
            value={accountId}
            onChange={(e) => setAccountId(e.target.value)}
            options={[
              { value: '', label: t(matchingAccounts.length > 0 ? 'entry.choose' : 'entry.noAccount') },
              ...matchingAccounts.map((a) => ({
                value: a.id,
                label: `${a.name} (${a.currency} · ${t(`kinds.${a.kind}`)})`,
              })),
            ]}
          />
        )}

        <Notes message={error} />

        <div className="flex flex-wrap gap-2">
          {p.status === 'pending' && (
            <>
              <Button
                type="button"
                disabled={busy || (p.needs_account_pick && !accountId)}
                onClick={() =>
                  void run(() =>
                    acceptSplit(p.id, {
                      ...(p.proposed_kind === 'expense_paid_by_friend' && category ? { category } : {}),
                      ...(accountId ? { account_id: accountId } : {}),
                    }),
                  )
                }
              >
                {t('splits.accept')}
              </Button>
              <Button type="button" variant="outline" disabled={busy} onClick={() => void run(() => declineSplit(p.id))}>
                {t('splits.decline')}
              </Button>
            </>
          )}
          {p.status === 'sender_updated' && (
            <>
              <Button
                type="button"
                disabled={busy || (p.needs_account_pick && !accountId)}
                onClick={() =>
                  void run(() =>
                    acceptSplit(p.id, {
                      ...(p.proposed_kind === 'expense_paid_by_friend' && category ? { category } : {}),
                      ...(accountId ? { account_id: accountId } : {}),
                    }),
                  )
                }
              >
                {t('splits.applyUpdate')}
              </Button>
              <Button type="button" variant="outline" disabled={busy} onClick={() => void run(() => declineSplit(p.id))}>
                {t('splits.keepMine')}
              </Button>
            </>
          )}
          {p.status === 'sender_voided' && (
            <>
              <Button type="button" variant="destructive" disabled={busy} onClick={() => void run(() => applyVoidSplit(p.id))}>
                {t('splits.voidMine')}
              </Button>
              <Button type="button" variant="outline" disabled={busy} onClick={() => void run(() => declineSplit(p.id))}>
                {t('splits.keepMine')}
              </Button>
            </>
          )}
        </div>
      </CardContent>
    </Card>
  )
}

function SummaryList({ items }: { items: Proposal[] }) {
  const { t, i18n } = useTranslation()
  return (
    <ul className="divide-y rounded-xl shadow-soft">
      {items.map((p) => (
        <li key={p.id} className="flex flex-wrap items-center justify-between gap-2 p-3 text-sm">
          <div className="min-w-0 flex-1">
            <p className="font-medium wrap-anywhere">
              {p.peer_display_name} · {t(`splits.kinds.${p.proposed_kind}`)}
            </p>
            <p className="text-xs text-muted-foreground">
              {formatDate(p.occurred_on, i18n.language)}
              {p.description ? ` · ${p.description}` : ''}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="tabular-nums">{formatMoney(p.amount, i18n.language)}</span>
            <span className="rounded-full border px-2 py-0.5 text-xs text-muted-foreground">
              {t(`splits.statuses.${p.status}`)}
            </span>
            {p.entry_id && !p.recipient_entry_void && (
              <Link to={`/entries/${p.entry_id}`} className="text-xs underline">
                {t('splits.viewEntry')}
              </Link>
            )}
          </div>
        </li>
      ))}
    </ul>
  )
}

export default function SplitsPage() {
  const { t } = useTranslation()
  const splits = useSplits()
  const accounts = useAccounts()
  const categories = useCategories()
  const refresh = useRefreshLedger()

  if (splits.isPending) {
    return (
      <div className="mx-auto flex max-w-xl flex-col gap-4">
        <BackLink to="/people" />
        <h1 className="text-2xl font-bold tracking-tight">{t('splits.title')}</h1>
        <ListSkeleton rows={3} />
      </div>
    )
  }
  if (splits.isError && !splits.data) {
    return (
      <div className="mx-auto flex max-w-xl flex-col gap-4">
        <BackLink to="/people" />
        <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
      </div>
    )
  }

  const incoming = splits.data?.incoming ?? []
  const outgoing = splits.data?.outgoing ?? []
  const needsReview = incoming.filter((p) => ACTIONABLE.has(p.status))
  const history = incoming.filter((p) => !ACTIONABLE.has(p.status))

  return (
    <div className="mx-auto flex max-w-xl flex-col gap-6">
      <div className="flex flex-col gap-1">
        <BackLink to="/people" />
        <h1 className="text-2xl font-bold tracking-tight">{t('splits.title')}</h1>
      </div>

      {splits.isError && <p role="alert" className="text-sm text-destructive">{t('errors.stale')}</p>}

      <section className="flex flex-col gap-3">
        <h2 className="text-lg font-semibold">{t('splits.needsReview')}</h2>
        {needsReview.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('splits.emptyPending')}</p>
        ) : (
          needsReview.map((p) => (
            <IncomingCard
              key={`${p.id}-${p.version}-${p.status}`}
              proposal={p}
              accounts={accounts.data ?? []}
              categories={categories.data ?? []}
              onDone={refresh}
            />
          ))
        )}
      </section>

      <section className="flex flex-col gap-3">
        <h2 className="text-lg font-semibold">{t('splits.history')}</h2>
        {history.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('splits.emptyHistory')}</p>
        ) : (
          <SummaryList items={history} />
        )}
      </section>

      {outgoing.length > 0 && (
        <section className="flex flex-col gap-3">
          <h2 className="text-lg font-semibold">{t('splits.sent')}</h2>
          <SummaryList items={outgoing} />
        </section>
      )}
    </div>
  )
}
