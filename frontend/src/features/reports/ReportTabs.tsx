import { ArrowLeftRight, CalendarClock, Landmark, PieChart, Target } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { NavLink } from 'react-router'

const tabs = [
  { to: '/reports', label: 'reports.cashFlow', Icon: ArrowLeftRight },
  { to: '/reports/spending', label: 'reports.spending', Icon: PieChart },
  { to: '/reports/budgets', label: 'reports.budgets', Icon: Target },
  { to: '/reports/net-worth', label: 'reports.netWorth', Icon: Landmark },
  { to: '/reports/forecast', label: 'reports.forecast', Icon: CalendarClock },
]

/** Pill-style dashboard links between the reports. */
export function ReportTabs() {
  const { t } = useTranslation()
  return (
    <nav
      aria-label={t('nav.reports')}
      className="-mx-4 flex gap-1.5 overflow-x-auto px-4 py-1 sm:mx-0 sm:rounded-xl sm:bg-muted/60 sm:p-1 [scrollbar-width:none]"
    >
      {tabs.map(({ to, label, Icon }) => (
        <NavLink
          key={to}
          to={to}
          end
          className="press flex h-10 shrink-0 items-center gap-1.5 rounded-lg px-3 text-sm font-medium text-muted-foreground hover:text-foreground aria-[current=page]:bg-background aria-[current=page]:text-foreground aria-[current=page]:shadow-xs dark:aria-[current=page]:bg-card"
        >
          <Icon aria-hidden className="size-4" />
          {t(label)}
        </NavLink>
      ))}
    </nav>
  )
}
