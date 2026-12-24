import { useTranslation } from 'react-i18next'
import { NavLink } from 'react-router'
import { buttonVariants } from '@/components/ui/button'
import { cn } from '@/lib/utils'

const tabs = [
  { to: '/reports', label: 'reports.cashFlow' },
  { to: '/reports/spending', label: 'reports.spending' },
  { to: '/reports/budgets', label: 'reports.budgets' },
  { to: '/reports/net-worth', label: 'reports.netWorth' },
  { to: '/reports/forecast', label: 'reports.forecast' },
]

/** Links between the reports. */
export function ReportTabs() {
  const { t } = useTranslation()
  return (
    <nav aria-label={t('nav.reports')} className="flex flex-wrap gap-2">
      {tabs.map(({ to, label }) => (
        <NavLink key={to} to={to} end className={({ isActive }) => cn(buttonVariants({ variant: isActive ? 'default' : 'outline' }))}>
          {t(label)}
        </NavLink>
      ))}
    </nav>
  )
}
