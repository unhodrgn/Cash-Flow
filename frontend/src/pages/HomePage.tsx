import { useTranslation } from 'react-i18next'
import { Link, useNavigate } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { useMe } from '@/features/auth/useMe'
import { AccountForm } from '@/features/ledger/AccountForm'
import { formatDate, todayIn } from '@/features/ledger/date'
import { EntryForm } from '@/features/ledger/EntryForm'
import { EntryList } from '@/features/ledger/EntryList'
import { formatMoney } from '@/features/ledger/money'
import { useAccounts, useEntries, useToConfirm } from '@/features/ledger/useLedger'
import { useBills } from '@/features/planning/usePlanning'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']

/** The first step of a new user. */
function FirstAccount({ me }: { me: Schemas['Me'] }) {
  const { t } = useTranslation()
  const navigate = useNavigate()
  return (
    <Card className="w-full max-w-sm">
      <CardHeader>
        <h2 className="text-lg font-medium">{t('home.firstAccount')}</h2>
      </CardHeader>
      <CardContent>
        <AccountForm me={me} onSaved={() => void navigate('/accounts')} />
      </CardContent>
    </Card>
  )
}

/** The cash the user has today, each currency on its own. */
function Cash({ me, accounts }: { me: Schemas['Me']; accounts: Schemas['AccountView'][] }) {
  const { t, i18n } = useTranslation()
  const totals = new Map<string, number>()
  for (const { archived, is_cash, balance } of accounts) {
    if (is_cash && !archived) totals.set(balance.currency, (totals.get(balance.currency) ?? 0) + balance.amount_minor)
  }
  if (totals.size === 0) return null
  return (
    <section aria-labelledby="cash" className="w-full max-w-sm">
      <h2 id="cash" className="font-medium">
        {t('accounts.groupCash')} · {formatDate(todayIn(me.timezone), i18n.language)}
      </h2>
      <Link to="/reports/net-worth" className="block underline">
        {[...totals].map(([currency, amount_minor]) => (
          <p key={currency} className="text-lg tabular-nums">{formatMoney({ amount_minor, currency }, i18n.language)}</p>
        ))}
      </Link>
    </section>
  )
}

/** The entries without a category, and their total in each currency. */
function ToConfirm() {
  const { t, i18n } = useTranslation()
  const { data } = useToConfirm()
  if (!data?.count) return null
  return (
    <Link to="/entries?status=to_confirm" className="font-medium underline">
      {t('entry.isToConfirm')}: {[data.count, ...data.amounts.map((m) => formatMoney(m, i18n.language))].join(' · ')}
    </Link>
  )
}

/** Active bills overdue or due soon. */
function UpcomingBills() {
  const { t, i18n } = useTranslation()
  const { data } = useBills()
  const upcoming = data?.filter((b) => b.active && (b.due_state === 'overdue' || b.due_state === 'due_today' || b.due_state === 'due_soon')).slice(0, 3) ?? []
  if (upcoming.length === 0) return null
  return (
    <section aria-labelledby="upcoming-bills" className="w-full max-w-sm">
      <div className="flex items-baseline justify-between gap-2">
        <h2 id="upcoming-bills" className="font-medium">{t('bills.upcomingTitle')}</h2>
        <Link to="/bills" className="text-sm underline">{t('bills.manageAll')}</Link>
      </div>
      <ul className="divide-y text-sm">
        {upcoming.map((bill) => (
          <li key={bill.id} className="flex items-center justify-between gap-2 py-1.5">
            <span className="min-w-0 wrap-anywhere">
              {bill.name} · {t(`bills.dueStates.${bill.due_state}`)}
            </span>
            <span className="shrink-0 tabular-nums">{formatMoney(bill.amount, i18n.language)}</span>
          </li>
        ))}
      </ul>
    </section>
  )
}

export default function HomePage() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  const { data: accounts, isError } = useAccounts()
  const entries = useEntries()
  if (!me) return null
  return (
    <div className="mx-auto flex max-w-sm flex-col gap-4">
      <h1 className="text-xl font-semibold">{t('home.greeting', { name: me.display_name })}</h1>
      {accounts?.length === 0 ? (
        <FirstAccount me={me} />
      ) : (
        <Card>
          <CardContent>
            <EntryForm />
          </CardContent>
        </Card>
      )}
      {accounts && (isError || (entries.isError && entries.data)) && <p role="alert" className="text-sm text-destructive">{t('errors.stale')}</p>}
      {accounts && <Cash me={me} accounts={accounts} />}
      <ToConfirm />
      <UpcomingBills />
      {!!entries.data?.pages[0].items.length && (
        <section>
          <h2 className="font-medium">{t('entry.list')}</h2>
          <EntryList limit={5} quiet />
          <Link to="/entries" className="underline">{t('entry.allEntries')}</Link>
        </section>
      )}
    </div>
  )
}
