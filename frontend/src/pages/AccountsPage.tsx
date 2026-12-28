import { Banknote, CreditCard, HandCoins, KeyRound, Landmark, Package, Wallet, type LucideIcon } from 'lucide-react'
import { createElement } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { ListSkeleton } from '@/components/ui/skeleton'
import { useMe } from '@/features/auth/useMe'
import { AccountForm } from '@/features/ledger/AccountForm'
import { ListHeader } from '@/features/ledger/ListHeader'
import { formatMoney } from '@/features/ledger/money'
import { useAccounts } from '@/features/ledger/useLedger'
import { debtKinds } from '@/i18n/options'
import type { components } from '@/lib/api/schema'

type Account = components['schemas']['AccountView']

const icons: Record<string, LucideIcon> = { bank: Landmark, cash: Banknote, wallet: Wallet, deposit: KeyRound, credit_card: CreditCard, loan: HandCoins }

function AddAccount({ onSaved }: { onSaved: () => void }) {
  const { data: me } = useMe()
  return me && <AccountForm me={me} onSaved={onSaved} />
}

function AccountList({ accounts }: { accounts: Account[] }) {
  const { t, i18n } = useTranslation()
  return (
    <ul>
      {accounts.map((a) => (
        <li key={a.id}>
          <Link to={`/accounts/${a.id}`} className="press -mx-2 flex items-center gap-3 rounded-lg px-2 py-2.5 hover:bg-muted">
            <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary text-secondary-foreground">{createElement(icons[a.kind] ?? Package, { 'aria-hidden': true, className: 'size-5' })}</span>
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="font-medium wrap-anywhere">{a.name}</span>
              <span className="text-sm text-muted-foreground">{t(`kinds.${a.kind}`)}</span>
            </span>
            <span className="shrink-0 font-semibold tabular-nums">{formatMoney(a.balance, i18n.language)}</span>
          </Link>
        </li>
      ))}
    </ul>
  )
}

export default function AccountsPage() {
  const { t } = useTranslation()
  const { data: accounts, isPending, isError } = useAccounts()

  const open = accounts?.filter((a) => !a.archived) ?? []
  const archived = accounts?.filter((a) => a.archived) ?? []
  const isDebt = (a: Account) => debtKinds.includes(a.kind)
  const groups = [
    { title: 'accounts.groupCash', items: open.filter((a) => a.is_cash) },
    { title: 'accounts.groupAssets', items: open.filter((a) => !a.is_cash && !isDebt(a)) },
    { title: 'accounts.groupDebts', items: open.filter(isDebt) },
  ].filter((g) => g.items.length > 0)

  return (
    <div className="flex flex-col gap-6">
      <ListHeader title={t('accounts.title')} add={t('accounts.add')} Form={AddAccount} />
      {isError && <p role="alert" className="text-sm text-destructive">{t(accounts ? 'errors.stale' : 'errors.unknown')}</p>}
      {isPending && !accounts && <ListSkeleton rows={4} />}
      {groups.map((g) => (
        <section key={g.title}>
          <h2 className="text-lg font-semibold">{t(g.title)}</h2>
          <AccountList accounts={g.items} />
        </section>
      ))}
      {archived.length > 0 && (
        <details>
          <summary className="font-medium">{t('accounts.archived')}</summary>
          <AccountList accounts={archived} />
        </details>
      )}
    </div>
  )
}
