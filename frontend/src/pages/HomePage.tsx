import { useTranslation } from 'react-i18next'
import { useMe } from '@/features/auth/useMe'
import { HealthBadge } from '@/features/health/HealthBadge'

export default function HomePage() {
  const { t } = useTranslation()
  const { data: me } = useMe()
  return (
    <div className="flex flex-col items-start gap-4">
      {me && <h1 className="text-xl font-semibold">{t('home.greeting', { name: me.display_name })}</h1>}
      <p className="text-lg text-muted-foreground">{t('home.tagline')}</p>
      <HealthBadge />
    </div>
  )
}
