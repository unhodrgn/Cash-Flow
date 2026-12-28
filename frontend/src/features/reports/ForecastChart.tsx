import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { formatDate } from '@/features/ledger/date'
import { formatMoney } from '@/features/ledger/money'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']
type CurrencyForecast = Schemas['CurrencyForecast']

type Props = {
  currency: CurrencyForecast
  from: string
  to: string
  selectedDate: string | null
  onSelectDate: (iso: string | null) => void
}

const MS_PER_DAY = 86_400_000
const WIDTH = 600
const HEIGHT = 160
const PAD_X = 12
const PAD_Y = 14
const PLOT_W = WIDTH - PAD_X * 2
const PLOT_H = HEIGHT - PAD_Y * 2

function buildSeries(currency: CurrencyForecast, from: string, to: string) {
  const dayByIso = new Map(currency.days.map((d) => [d.date, d]))
  const points: { iso: string; value: number; hasEvents: boolean }[] = []
  let running = currency.opening_cash.amount_minor
  const startMs = Date.parse(`${from}T00:00:00Z`)
  const endMs = Date.parse(`${to}T00:00:00Z`)
  for (let ms = startMs; ms <= endMs; ms += MS_PER_DAY) {
    const iso = new Date(ms).toISOString().slice(0, 10)
    const day = dayByIso.get(iso)
    if (day) running = day.closing_cash.amount_minor
    points.push({ iso, value: running, hasEvents: Boolean(day && day.events.length > 0) })
  }
  return points
}

/** Lightweight pure-SVG line chart of projected end-of-day cash balance. */
export function ForecastChart({ currency, from, to, selectedDate, onSelectDate }: Props) {
  const { t, i18n } = useTranslation()
  const gradientId = useId()
  const points = buildSeries(currency, from, to)
  if (points.length === 0) return null

  const rawMin = Math.min(...points.map((p) => p.value))
  const rawMax = Math.max(...points.map((p) => p.value))
  let minVal = rawMin
  let maxVal = rawMax
  if (minVal < 0 && maxVal > 0) {
    // Zero is already inside [minVal, maxVal].
  } else if (minVal === maxVal) {
    const pad = Math.max(Math.abs(minVal) * 0.1, 1)
    minVal -= pad
    maxVal += pad
  }
  const span = maxVal - minVal || 1
  const xOf = (idx: number) =>
    points.length === 1 ? WIDTH / 2 : PAD_X + (idx / (points.length - 1)) * PLOT_W
  const yOf = (val: number) => PAD_Y + ((maxVal - val) / span) * PLOT_H
  const zeroY = Math.max(PAD_Y, Math.min(PAD_Y + PLOT_H, yOf(0)))

  const coords = points.map((p, idx) => ({ ...p, x: xOf(idx), y: yOf(p.value) }))
  const linePath = coords
    .map((c, idx) => `${idx === 0 ? 'M' : 'L'}${c.x.toFixed(1)},${c.y.toFixed(1)}`)
    .join(' ')
  const areaBottomY = PAD_Y + PLOT_H
  const areaPath =
    rawMin >= 0 && coords.length > 1
      ? `${linePath} L${coords[coords.length - 1].x.toFixed(1)},${areaBottomY.toFixed(1)} L${coords[0].x.toFixed(1)},${areaBottomY.toFixed(1)} Z`
      : ''

  const markers = coords.filter(
    (c) =>
      c.hasEvents ||
      c.iso === selectedDate ||
      (c.iso === currency.lowest_on && currency.lowest_cash.amount_minor < 0),
  )

  return (
    <Card>
      <CardHeader className="flex flex-row flex-wrap items-baseline justify-between gap-2 pb-2">
        <h2 className="text-lg font-semibold">{t('forecast.chartTitle')}</h2>
        <div className="flex flex-wrap gap-x-3 text-xs text-muted-foreground tabular-nums">
          <span className={rawMin < 0 ? 'text-destructive' : undefined}>
            {formatMoney({ amount_minor: rawMin, currency: currency.currency }, i18n.language)}
          </span>
          <span>–</span>
          <span>
            {formatMoney({ amount_minor: rawMax, currency: currency.currency }, i18n.language)}
          </span>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-1.5">
        <svg
          viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
          role="img"
          aria-label={t('forecast.chartSummary', {
            from: formatDate(from, i18n.language),
            to: formatDate(to, i18n.language),
            lowest: formatMoney(currency.lowest_cash, i18n.language),
          })}
          className="h-40 w-full overflow-visible"
        >
          <defs>
            <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="var(--primary-text)" stopOpacity="0.18" />
              <stop offset="100%" stopColor="var(--primary-text)" stopOpacity="0.02" />
            </linearGradient>
          </defs>

          <line x1={PAD_X} y1={PAD_Y} x2={WIDTH - PAD_X} y2={PAD_Y} stroke="var(--border)" strokeWidth="1" />
          <line x1={PAD_X} y1={PAD_Y + PLOT_H} x2={WIDTH - PAD_X} y2={PAD_Y + PLOT_H} stroke="var(--border)" strokeWidth="1" />

          {rawMin < 0 && (
            <rect
              x={PAD_X}
              y={yOf(Math.min(0, maxVal))}
              width={PLOT_W}
              height={Math.max(0, PAD_Y + PLOT_H - yOf(Math.min(0, maxVal)))}
              fill="var(--negative-soft)"
            />
          )}

          {rawMin < 0 && rawMax > 0 && (
            <line
              x1={PAD_X}
              y1={zeroY}
              x2={WIDTH - PAD_X}
              y2={zeroY}
              stroke="var(--destructive)"
              strokeOpacity="0.6"
              strokeWidth="1"
              strokeDasharray="4 4"
            />
          )}

          {rawMin >= 0 && areaPath && <path d={areaPath} fill={`url(#${gradientId})`} />}
          <path
            d={linePath}
            fill="none"
            stroke={rawMax < 0 ? 'var(--destructive)' : 'var(--primary-text)'}
            strokeWidth="2.5"
            strokeLinejoin="round"
            strokeLinecap="round"
          />

          {markers.map((m) => {
            const isSelected = m.iso === selectedDate
            const isNeg = m.value < 0
            const color = isNeg ? 'var(--destructive)' : 'var(--primary-text)'
            const label = `${formatDate(m.iso, i18n.language)}: ${formatMoney(
              { amount_minor: m.value, currency: currency.currency },
              i18n.language,
            )}`
            return (
              <g
                key={m.iso}
                className="cursor-pointer"
                onClick={() => onSelectDate(isSelected ? null : m.iso)}
              >
                <title>{label}</title>
                {isSelected && (
                  <circle cx={m.x} cy={m.y} r="7" fill="none" stroke={color} strokeWidth="2" strokeOpacity="0.5" />
                )}
                <circle cx={m.x} cy={m.y} r={isSelected ? '4.5' : '3.5'} fill={color} stroke="var(--card)" strokeWidth="1.5" />
              </g>
            )
          })}
        </svg>
        <div className="flex justify-between text-xs text-muted-foreground tabular-nums">
          <span>{formatDate(from, i18n.language)}</span>
          <span>{formatDate(to, i18n.language)}</span>
        </div>
      </CardContent>
    </Card>
  )
}
