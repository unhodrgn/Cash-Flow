import { useTranslation } from 'react-i18next'
import { formatDate } from '@/features/ledger/date'
import type { components } from '@/lib/api/schema'
import { formatRate } from './rate'

export const PROVIDER_URL = 'https://www.exchangerate-api.com'

/** Required attribution link for the free ExchangeRate-API Open Access feed. */
export function ProviderLink() {
  return (
    <a href={PROVIDER_URL} target="_blank" rel="noreferrer" className="inline-flex min-h-11 items-center text-sm text-muted-foreground underline">
      Rates By Exchange Rate API
    </a>
  )
}

/** One rate with its direction, source date, source name and a note when no earlier rate exists. */
export function RateLine({ rate, on }: { rate: components['schemas']['RateView']; on: string }) {
  const { t, i18n } = useTranslation()
  const parts = [
    `1 ${rate.from} = ${formatRate(rate.rate, i18n.language)} ${rate.to}`,
    formatDate(rate.date, i18n.language),
    t(`rates.source.${rate.source}`),
  ]
  if (rate.date > on) parts.push(t('rates.noEarlier'))
  return <span>{parts.join(' · ')}</span>
}
