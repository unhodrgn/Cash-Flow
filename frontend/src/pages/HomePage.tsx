import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { useMe } from '@/features/auth/useMe'
import { AccountForm } from '@/features/ledger/AccountForm'
import { EntryForm } from '@/features/ledger/EntryForm'
import { useAccounts, useEntries } from '@/features/ledger/useLedger'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']

/** The first step of a new user. */
function FirstAccount({ me }: { me: Schemas['Me'] }) {
  const { t } = useTranslation()
  const navigate = useNavigate()
  return (
    <Card page className="w-full max-w-sm">
      <CardHeader>
        <h2 className="text-2xl font-bold tracking-tight">{t('home.firstAccount')}</h2>
      </CardHeader>
      <CardContent>
        <AccountForm me={me} onSaved={() => void navigate('/accounts')} />
      </CardContent>
    </Card>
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
      <h1 className="sr-only">{t('home.greeting', { name: me.display_name })}</h1>
      {accounts?.length === 0 ? (
        <FirstAccount me={me} />
      ) : (
        <Card page>
          <CardContent>
            <EntryForm />
          </CardContent>
        </Card>
      )}
      {accounts && (isError || (entries.isError && entries.data)) && <p role="alert" className="text-sm text-destructive">{t('errors.stale')}</p>}
    </div>
  )
}
