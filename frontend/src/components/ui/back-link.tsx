import { ArrowLeft } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { cn } from '@/lib/utils'

/** Back navigation link for detail and settings sub-pages in standalone PWA mode. */
export function BackLink({ to, className }: { to: string; className?: string }) {
  const { t } = useTranslation()
  return (
    <Link
      to={to}
      className={cn(
        'inline-flex min-h-11 items-center gap-1 self-start text-sm text-muted-foreground hover:text-foreground',
        className,
      )}
    >
      <ArrowLeft aria-hidden className="size-4" />
      {t('nav.back')}
    </Link>
  )
}
