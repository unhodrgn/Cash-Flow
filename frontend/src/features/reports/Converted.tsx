import { useId, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { CardContent, CardHeader } from '@/components/ui/card'
import { ProviderLink, RateLine } from '@/features/rates/RateLine'
import type { components } from '@/lib/api/schema'

type RateView = components['schemas']['RateView']
export type RateNote = { rate: RateView; on: string }

type Props = {
  title: string
  /** `null` shows the missing-rate message. */
  rates: RateNote[] | null
  note?: string
  children?: ReactNode | ((titleId: string) => ReactNode)
}

const cardClass =
  'group/card flex flex-col gap-(--card-spacing) overflow-clip rounded-xl border-t-2 border-t-primary-text bg-card py-(--card-spacing) text-sm text-card-foreground shadow-soft [--card-spacing:--spacing(4)]'

/** Converted summary in the user's base currency, with its rates and links. */
export function Converted({ title, rates, note, children }: Props) {
  const { t } = useTranslation()
  const id = useId()

  if (rates === null) {
    return (
      <section aria-labelledby={id} className={cardClass}>
        <CardHeader className="pb-2">
          <h2 id={id} className="text-lg font-semibold">{title}</h2>
        </CardHeader>
        <CardContent>
          <p className="text-sm text-muted-foreground">
            {t('reports.noRateYet')}{' '}
            <Link to="/rates" className="-my-3 inline-block py-3 underline">{t('rates.title')}</Link>
          </p>
        </CardContent>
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
  const usesProvider = rates.some(({ rate }) => rate.source === 'exchange_rate_api')

  return (
    <section aria-labelledby={id} className={cardClass}>
      <CardHeader className="pb-2">
        <h2 id={id} className="text-lg font-semibold">{title}</h2>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {typeof children === 'function' ? children(id) : children}
        {uniqueRates.length > 0 && (
          <details className="text-xs text-muted-foreground">
            <summary>
              {/* That one is later than the day it stands for must be seen without opening. */}
              {[t('rates.used'), uniqueRates.some(({ rate, on }) => rate.date > on) && t('rates.noEarlier')].filter(Boolean).join(' · ')}
            </summary>
            <ul className="flex flex-col gap-1">
              {uniqueRates.map(({ rate, on }) => (
                <li key={`${rate.from}-${rate.to}-${rate.rate}-${rate.date}-${rate.source}-${rate.date > on}`}>
                  <RateLine rate={rate} on={on} />
                </li>
              ))}
            </ul>
          </details>
        )}
        {note && <p className="text-xs text-muted-foreground">{note}</p>}
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
          <Link to="/rates" className="inline-flex min-h-11 items-center text-muted-foreground underline">{t('rates.title')}</Link>
          {usesProvider && <ProviderLink />}
        </div>
      </CardContent>
    </section>
  )
}
