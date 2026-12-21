import { useTranslation } from 'react-i18next'
import { HealthBadge } from '@/features/health/HealthBadge'

export default function HomePage() {
  const { t } = useTranslation()
  return (
    <div className="flex flex-col items-start gap-4">
      <p className="text-lg text-muted-foreground">{t('home.tagline')}</p>
      <HealthBadge />
    </div>
  )
}
