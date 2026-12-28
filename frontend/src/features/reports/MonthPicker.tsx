import { ChevronLeft, ChevronRight } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { monthName } from './months'
import type { useMonth } from './useReports'

/** Steps from month to month, optionally allowing future months (e.g. budgets). */
export function MonthPicker({ month, current, go, allowFuture = false }: ReturnType<typeof useMonth> & { allowFuture?: boolean }) {
  const { t, i18n } = useTranslation()
  return (
    <div className="-mx-3 flex items-center">
      <Button variant="ghost" size="icon" aria-label={t('reports.earlier')} onClick={() => go(-1)}><ChevronLeft aria-hidden className="size-5" /></Button>
      <span aria-live="polite" className="min-w-24 text-center text-lg font-semibold">{monthName(month, i18n.language)}</span>
      <Button variant="ghost" size="icon" aria-label={t('reports.later')} disabled={!allowFuture && month === current} onClick={() => go(1)}><ChevronRight aria-hidden className="size-5" /></Button>
    </div>
  )
}
