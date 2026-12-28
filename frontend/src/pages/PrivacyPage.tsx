import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { buttonVariants } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { useMe } from '@/features/auth/useMe'
import { cn } from '@/lib/utils'

const sections = ['stored', 'access', 'thirdParties', 'control'] as const

export default function PrivacyPage() {
  const { t } = useTranslation()
  const { data: me } = useMe()

  return (
    <Card page className="mx-auto w-full max-w-xl">
      <CardHeader>
        <h1 className="text-2xl font-bold tracking-tight">{t('privacy.title')}</h1>
      </CardHeader>
      <CardContent className="flex flex-col gap-5 text-sm leading-relaxed">
        <p className="text-muted-foreground">{t('privacy.intro')}</p>
        {sections.map((section) => (
          <section key={section} className="flex flex-col gap-1.5">
            <h2 className="font-medium text-foreground">{t(`privacy.${section}Title`)}</h2>
            <p className="text-muted-foreground">{t(`privacy.${section}Body`)}</p>
          </section>
        ))}
        <div>
          <Link to={me ? '/settings' : '/login'} className={cn(buttonVariants({ variant: 'outline' }))}>
            {t(me ? 'privacy.backToSettings' : 'privacy.backToLogin')}
          </Link>
        </div>
      </CardContent>
    </Card>
  )
}
