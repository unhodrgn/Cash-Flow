import { useTranslation } from 'react-i18next'
import type { components } from '@/lib/api/schema'
import { chartColor } from './chartColors'

type BalanceSheet = components['schemas']['BalanceSheet']
type Group = components['schemas']['Group']

const debtGroups = new Set<Group>(['cards', 'loans', 'payables'])

/** Pure visual Assets-vs-Debts ratio & asset-mix bars without duplicate text labels or table rows. */
export function NetWorthRatioBar({
  assets,
  liabilities,
}: {
  assets: number
  liabilities: number
}) {
  const { t } = useTranslation()
  const posAssets = Math.max(0, assets)
  const posDebts = Math.max(0, liabilities)
  const total = posAssets + posDebts
  if (total <= 0) return null

  const assetPct = Math.round((posAssets / total) * 100)
  const debtPct = 100 - assetPct

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between text-xs text-muted-foreground tabular-nums">
        <span>{assetPct}%</span>
        <span>
          {t('reports.debtRatio')}: {debtPct}%
        </span>
      </div>
      <div className="flex h-2.5 w-full overflow-hidden rounded-full bg-muted">
        {posAssets > 0 && (
          <div className="h-full bg-primary-text transition-all" style={{ width: `${(posAssets / total) * 100}%` }} />
        )}
        {posDebts > 0 && (
          <div className="h-full bg-destructive/80 transition-all" style={{ width: `${(posDebts / total) * 100}%` }} />
        )}
      </div>
    </div>
  )
}

export function NetWorthChart({ sheet }: { sheet: BalanceSheet }) {
  const { t } = useTranslation()
  const assetGroups = sheet.groups.filter((g) => !debtGroups.has(g.group) && g.total.amount_minor > 0)
  const assetSum = assetGroups.reduce((sum, g) => sum + g.total.amount_minor, 0)
  const hasRatio = Math.max(0, sheet.assets.amount_minor) + Math.max(0, sheet.liabilities.amount_minor) > 0
  const hasAssetMix = assetSum > 0 && assetGroups.length > 1
  if (!hasRatio && !hasAssetMix) return null

  return (
    <div className="mb-4 flex flex-col gap-3">
      <NetWorthRatioBar
        assets={sheet.assets.amount_minor}
        liabilities={sheet.liabilities.amount_minor}
      />
      {hasAssetMix && (
        <div className="flex flex-col gap-1.5">
          <span className="text-xs text-muted-foreground">{t('reports.assetMix')}</span>
          <div className="flex h-2 w-full overflow-hidden rounded-full bg-muted">
            {assetGroups.map((g, i) => {
              const pct = (g.total.amount_minor / assetSum) * 100
              return (
                <div
                  key={g.group}
                  title={`${t(`reports.groups.${g.group}`)}: ${Math.round(pct)}%`}
                  className="h-full"
                  style={{ width: `${pct}%`, backgroundColor: chartColor(i) }}
                />
              )
            })}
          </div>
        </div>
      )}
    </div>
  )
}
