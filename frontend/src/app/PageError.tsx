import { useTranslation } from 'react-i18next'
import { buttonVariants } from '@/components/ui/button'
import { cn } from '@/lib/utils'

export function PageError() {
  const { t } = useTranslation()
  return (
    <div className="flex flex-col items-start gap-3">
      <p role="alert" className="text-sm text-destructive">{t('errors.unknown')}</p>
      {/* Not a <Link>: React remembers a page that failed to load until the app starts again. */}
      <a href="/" className={cn(buttonVariants({ variant: 'outline' }))}>{t('nav.home')}</a>
    </div>
  )
}
