import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { useMe } from '@/features/auth/useMe'
import { AccountForm } from '@/features/ledger/AccountForm'
import { formatDate, todayIn } from '@/features/ledger/date'
import { NewEntryForm } from '@/features/ledger/EntryForm'
import { formatMoney } from '@/features/ledger/money'
import { useAccounts } from '@/features/ledger/useLedger'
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
      {[...totals].map(([currency, amount_minor]) => (
        <p key={currency} className="text-lg tabular-nums">{formatMoney({ amount_minor, currency }, i18n.language)}</p>
      ))}
    </section>
  )
}

export default function HomePage() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  const { data: accounts, isError } = useAccounts()
  if (!me) return null
  return (
    <div className="mx-auto flex max-w-sm flex-col gap-4">
      <h1 className="text-xl font-semibold">{t('home.greeting', { name: me.display_name })}</h1>
      {accounts?.length === 0 ? (
        <FirstAccount me={me} />
      ) : (
        <Card>
          <CardContent>
            <NewEntryForm />
          </CardContent>
        </Card>
      )}
      {accounts && isError && <p role="alert" className="text-sm text-destructive">{t('errors.stale')}</p>}
      {accounts && <Cash me={me} accounts={accounts} />}
    </div>
  )
}
