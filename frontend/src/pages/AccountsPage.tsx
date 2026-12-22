import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { useMe } from '@/features/auth/useMe'
import { AccountForm } from '@/features/ledger/AccountForm'
import { ListHeader } from '@/features/ledger/ListHeader'
import { formatMoney } from '@/features/ledger/money'
import { useAccounts } from '@/features/ledger/useLedger'
import { debtKinds } from '@/i18n/options'
import type { components } from '@/lib/api/schema'

type Account = components['schemas']['AccountView']

function AddAccount({ onSaved }: { onSaved: () => void }) {
  const { data: me } = useMe()
  return me && <AccountForm me={me} onSaved={onSaved} />
}

function AccountList({ accounts }: { accounts: Account[] }) {
  const { t, i18n } = useTranslation()
  return (
    <ul className="divide-y">
      {accounts.map((a) => (
        <li key={a.id}>
          <Link to={`/accounts/${a.id}`} className="flex items-center justify-between gap-3 py-2 hover:bg-muted">
            <span className="flex min-w-0 flex-col">
              <span className="wrap-anywhere">{a.name}</span>
              <span className="text-sm text-muted-foreground">{t(`kinds.${a.kind}`)}</span>
            </span>
            <span className="shrink-0 tabular-nums">{formatMoney(a.balance, i18n.language)}</span>
          </Link>
        </li>
      ))}
    </ul>
  )
}

export default function AccountsPage() {
  const { t } = useTranslation()
  const { data: accounts, isError } = useAccounts()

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
      {groups.map((g) => (
        <section key={g.title}>
          <h2 className="font-medium">{t(g.title)}</h2>
          <AccountList accounts={g.items} />
        </section>
      ))}
      {archived.length > 0 && (
        <details>
          <summary className="cursor-pointer font-medium">{t('accounts.archived')}</summary>
          <AccountList accounts={archived} />
        </details>
      )}
    </div>
  )
}
