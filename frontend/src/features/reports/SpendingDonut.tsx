import { useTranslation } from 'react-i18next'

export type DonutSlice = {
  key: string
  amount: number
  color: string
}

type Props = {
  slices: DonutSlice[]
  currency: string
  hoveredKey: string | null
  onHover: (key: string | null) => void
}

const SIZE = 180
const CENTER = SIZE / 2
const RADIUS = 66
const CIRCUMFERENCE = 2 * Math.PI * RADIUS

/**
 * Pure-SVG spending breakdown donut. Intentionally renders only numeric percentages
 * inside SVG so category name queries remain unambiguous in the list beside it.
 */
export function SpendingDonut({ slices, currency, hoveredKey, onHover }: Props) {
  const { t } = useTranslation()
  const positive = slices.filter((s) => s.amount > 0)
  const sliceSum = positive.reduce((sum, s) => sum + s.amount, 0)
  if (positive.length === 0 || sliceSum <= 0) return null

  const activeSlice = (hoveredKey && positive.find((s) => s.key === hoveredKey)) || positive[0]
  const activePct = Math.round((activeSlice.amount / sliceSum) * 100)

  const segments = positive.reduce<{ slice: DonutSlice; length: number; offset: number }[]>(
    (acc, slice) => {
      const length = (slice.amount / sliceSum) * CIRCUMFERENCE
      const prev = acc.at(-1)
      const offset = prev ? prev.offset + prev.length : 0
      return [...acc, { slice, length, offset }]
    },
    [],
  )

  return (
    <div className="mx-auto flex size-44 shrink-0 items-center justify-center sm:size-48">
      <svg
        viewBox={`0 0 ${SIZE} ${SIZE}`}
        role="img"
        aria-label={t('reports.chartSpendingSummary', { currency })}
        className="size-full"
        onMouseLeave={() => onHover(null)}
      >
        <g transform={`rotate(-90 ${CENTER} ${CENTER})`}>
          {segments.map(({ slice, length, offset }) => {
            const isHovered = hoveredKey === slice.key
            const dimmed = hoveredKey !== null && !isHovered
            return (
              <circle
                key={slice.key}
                cx={CENTER}
                cy={CENTER}
                r={RADIUS}
                fill="none"
                stroke={slice.color}
                strokeWidth={isHovered ? 26 : 22}
                strokeDasharray={`${Math.max(0, length - (positive.length > 1 ? 1.5 : 0))} ${CIRCUMFERENCE}`}
                strokeDashoffset={-offset}
                style={{
                  opacity: dimmed ? 0.38 : 1,
                  transition: 'opacity 160ms ease, stroke-width 160ms ease',
                  cursor: 'pointer',
                }}
                onMouseEnter={() => onHover(slice.key)}
              />
            )
          })}
        </g>
        <text
          x={CENTER}
          y={CENTER + 6}
          textAnchor="middle"
          className="fill-foreground text-2xl font-bold tabular-nums"
        >
          {activePct}%
        </text>
      </svg>
    </div>
  )
}
