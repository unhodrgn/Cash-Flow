import { useTranslation } from 'react-i18next'
import { NavLink } from 'react-router'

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
    <nav aria-label={t('nav.reports')} className="-mx-4 flex justify-between gap-3 overflow-x-auto border-b px-4 [scrollbar-width:none]">
      {tabs.map(({ to, label }) => (
        <NavLink key={to} to={to} end className="press -mb-px flex h-11 shrink-0 items-center border-b-2 border-transparent text-sm text-muted-foreground hover:text-foreground aria-[current=page]:border-foreground aria-[current=page]:font-semibold aria-[current=page]:text-foreground">
          {t(label)}
        </NavLink>
      ))}
    </nav>
  )
}
