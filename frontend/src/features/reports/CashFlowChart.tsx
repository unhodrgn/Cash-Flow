import { useTranslation } from 'react-i18next'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { formatMoney } from '@/features/ledger/money'
import { monthName } from './months'

export type CashFlowPoint = {
  inflow: number
  outflow: number
  net: number
  closing: number
}

type Props = {
  currency: string
  /** Oldest first (6 months). */
  months: string[]
  points: (CashFlowPoint | null)[]
}

const WIDTH = 600
const HEIGHT = 180
const PAD_X = 16
const PAD_TOP = 16
const PAD_BOTTOM = 12
const PLOT_W = WIDTH - PAD_X * 2
const PLOT_H = HEIGHT - PAD_TOP - PAD_BOTTOM
const BASE_Y = PAD_TOP + PLOT_H

/** Pure-SVG 6-month grouped bar chart comparing money in vs money out. */
export function CashFlowChart({ currency, months, points }: Props) {
  const { t, i18n } = useTranslation()
  const maxVal = Math.max(
    1,
    ...points.flatMap((p) => (p ? [Math.max(0, p.inflow), Math.max(0, p.outflow)] : [0])),
  )
  const slotW = PLOT_W / Math.max(months.length, 1)
  const barW = Math.min(26, slotW * 0.28)
  const gap = Math.min(6, slotW * 0.08)

  const heightOf = (val: number) => (Math.max(0, val) / maxVal) * PLOT_H
  const money = (amount_minor: number, signed = false) =>
    formatMoney({ amount_minor, currency }, i18n.language, signed)

  return (
    <Card>
      <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2 pb-2">
        <div className="flex items-center gap-2">
          <h2 className="text-lg font-semibold">{t('reports.chartCashFlow')}</h2>
          <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-medium text-muted-foreground">
            {currency}
          </span>
        </div>
        <div className="flex items-center gap-3 text-xs text-muted-foreground">
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden className="size-2.5 rounded-sm bg-primary-text" />
            {t('reports.moneyIn')}
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden className="size-2.5 rounded-sm bg-destructive/75" />
            {t('reports.moneyOut')}
          </span>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-1.5">
        <svg
          viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
          role="img"
          aria-label={t('reports.chartCashFlowSummary', { currency })}
          className="h-44 w-full"
        >
          {[0, 0.5, 1].map((frac) => {
            const y = PAD_TOP + PLOT_H * (1 - frac)
            return (
              <line
                key={frac}
                x1={PAD_X}
                y1={y}
                x2={WIDTH - PAD_X}
                y2={y}
                stroke="var(--border)"
                strokeWidth="1"
              />
            )
          })}

          {months.map((month, i) => {
            const p = points[i]
            const xCenter = PAD_X + slotW * i + slotW / 2
            const isLast = i === months.length - 1
            const inH = p ? heightOf(p.inflow) : 0
            const outH = p ? heightOf(p.outflow) : 0
            const summary = p
              ? `${monthName(month, i18n.language)} · +${money(p.inflow)} / -${money(p.outflow)} (${money(p.net, true)})`
              : monthName(month, i18n.language)

            return (
              <g key={month}>
                <title>{summary}</title>
                {isLast && (
                  <rect
                    x={PAD_X + slotW * i + 4}
                    y={PAD_TOP - 4}
                    width={Math.max(0, slotW - 8)}
                    height={PLOT_H + 8}
                    rx="8"
                    fill="var(--muted)"
                    fillOpacity="0.6"
                  />
                )}
                {p && p.inflow > 0 && (
                  <rect
                    x={xCenter - gap / 2 - barW}
                    y={BASE_Y - Math.max(inH, 2)}
                    width={barW}
                    height={Math.max(inH, 2)}
                    rx="4"
                    fill="var(--primary-text)"
                  />
                )}
                {p && p.outflow > 0 && (
                  <rect
                    x={xCenter + gap / 2}
                    y={BASE_Y - Math.max(outH, 2)}
                    width={barW}
                    height={Math.max(outH, 2)}
                    rx="4"
                    fill="var(--destructive)"
                    fillOpacity="0.75"
                  />
                )}
              </g>
            )
          })}
        </svg>
        <div
          className="grid gap-1 text-center text-xs text-muted-foreground"
          style={{ gridTemplateColumns: `repeat(${months.length}, minmax(0, 1fr))` }}
        >
          {months.map((month, i) => (
            <span key={month} className={i === months.length - 1 ? 'font-medium text-foreground' : undefined}>
              {new Intl.DateTimeFormat(i18n.language, { month: 'short', timeZone: 'UTC' }).format(
                new Date(`${month}-01T00:00:00Z`),
              )}
            </span>
          ))}
        </div>
      </CardContent>
    </Card>
  )
}
