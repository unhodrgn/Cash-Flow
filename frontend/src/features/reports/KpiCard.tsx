import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

type Props = {
  label: string
  value: string
  sub?: string
  icon?: ReactNode
  tone?: 'positive' | 'negative' | 'neutral'
}

/** Compact KPI metric tile used at the top of report dashboards. */
export function KpiCard({ label, value, sub, icon, tone = 'neutral' }: Props) {
  return (
    <div className="flex min-w-0 flex-col gap-1 rounded-xl border bg-card p-3.5 shadow-soft">
      <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
        <span className="truncate">{label}</span>
        {icon && <span className="shrink-0 opacity-70">{icon}</span>}
      </div>
      <div
        className={cn(
          'truncate text-lg font-bold tracking-tight tabular-nums sm:text-xl',
          tone === 'positive' && 'text-primary-text',
          tone === 'negative' && 'text-destructive',
        )}
      >
        {value}
      </div>
      {sub && <div className="truncate text-xs text-muted-foreground tabular-nums">{sub}</div>}
    </div>
  )
}
