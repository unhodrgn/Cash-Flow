import { useTranslation } from 'react-i18next'
import { useIsLoading } from '@/lib/loading'

export function LoadingBar() {
  const { t } = useTranslation()
  if (!useIsLoading()) return null
  return (
    // Invisible for the first 300 ms, so a fast load does not flash.
    <div role="progressbar" aria-label={t('app.loading')} className="fixed inset-x-0 top-0 z-50 animate-in fade-in-0 delay-300 fill-mode-backwards">
      <div className="h-1 animate-pulse bg-primary-text motion-reduce:animate-none" />
    </div>
  )
}
