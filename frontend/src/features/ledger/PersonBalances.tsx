import { useTranslation } from 'react-i18next'
import { cn } from '@/lib/utils'
import { formatMoney, type Money } from './money'

/** Who owes whom, one line per currency. */
export function PersonBalances({ balances }: { balances: Money[] }) {
  const { t, i18n } = useTranslation()
  if (balances.length === 0) return <span className="text-muted-foreground">{t('people.settled')}</span>
  return balances.map(({ amount_minor, currency }) => (
    <span key={currency} className={cn('tabular-nums', amount_minor > 0 ? 'text-primary-text' : 'text-destructive')}>
      {t(amount_minor > 0 ? 'people.owesYou' : 'people.youOwe', {
        amount: formatMoney({ amount_minor: Math.abs(amount_minor), currency }, i18n.language),
      })}
    </span>
  ))
}
