import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { useMe } from '@/features/auth/useMe'
import { HealthBadge } from '@/features/health/HealthBadge'
import { AccountForm } from '@/features/ledger/AccountForm'
import { useAccounts } from '@/features/ledger/useLedger'
import type { components } from '@/lib/api/schema'

/** The first step of a new user; nothing once there is an account. */
function FirstAccount({ me }: { me: components['schemas']['Me'] }) {
  const { t } = useTranslation()
  const navigate = useNavigate()
  const { data: accounts } = useAccounts()
  if (accounts?.length !== 0) return null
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

export default function HomePage() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  return (
    <div className="flex flex-col items-start gap-4">
      {me && <h1 className="text-xl font-semibold">{t('home.greeting', { name: me.display_name })}</h1>}
      <p className="text-lg text-muted-foreground">{t('home.tagline')}</p>
      {me && <FirstAccount me={me} />}
      <HealthBadge />
    </div>
  )
}
