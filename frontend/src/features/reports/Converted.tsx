import { useId, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { ProviderLink, RateLine } from '@/features/rates/RateLine'
import type { components } from '@/lib/api/schema'

type RateView = components['schemas']['RateView']
export type RateNote = { rate: RateView; on: string }

type Props = {
  title: string
  /** `null` shows the missing-rate message; pass `[]` when rates are already rendered inside `children`. */
  rates: RateNote[] | null
  /** Rates already rendered inside `children`, so the provider link shows whenever any came from it. */
  usedRates?: RateView[]
  note?: string
  children?: ReactNode | ((titleId: string) => ReactNode)
}

/** Converted summary in the user's base currency, with its rates and links. */
export function Converted({ title, rates, usedRates = [], note, children }: Props) {
  const { t } = useTranslation()
  const id = useId()

  if (rates === null) {
    return (
      <section className="flex flex-col gap-2 rounded-lg border bg-background p-3">
        <h2 id={id} className="font-medium">{title}</h2>
        <p className="text-sm text-muted-foreground">
          {t('reports.noRateYet')}{' '}
          <Link to="/rates" className="-my-3 inline-block py-3 underline">{t('rates.title')}</Link>
        </p>
      </section>
    )
  }

  const seen = new Set<string>()
  const uniqueRates = rates.filter(({ rate: r, on }) => {
    const key = `${r.from}-${r.to}-${r.rate}-${r.date}-${r.source}-${r.date > on}`
    if (seen.has(key)) return false
    seen.add(key)
    return true
  })
  const usesProvider = [...rates.map((item) => item.rate), ...usedRates].some((r) => r.source === 'exchange_rate_api')

  return (
    <section className="flex flex-col gap-2 rounded-lg border bg-background p-3">
      <h2 id={id} className="font-medium">{title}</h2>
      {typeof children === 'function' ? children(id) : children}
      {uniqueRates.length > 0 && (
        <ul className="flex flex-col gap-1 text-xs text-muted-foreground">
          {uniqueRates.map(({ rate, on }) => (
            <li key={`${rate.from}-${rate.to}-${rate.rate}-${rate.date}-${rate.source}-${rate.date > on}`}>
              <RateLine rate={rate} on={on} />
            </li>
          ))}
        </ul>
      )}
      {note && <p className="text-xs text-muted-foreground">{note}</p>}
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
        <Link to="/rates" className="inline-flex min-h-11 items-center text-muted-foreground underline">{t('rates.title')}</Link>
        {usesProvider && <ProviderLink />}
      </div>
    </section>
  )
}
