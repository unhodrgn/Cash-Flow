import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { BackLink } from '@/components/ui/back-link'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { ConfirmDeleteBox } from '@/components/ui/confirm-delete'
import { ListSkeleton } from '@/components/ui/skeleton'
import { formatDate, todayIn } from '@/features/ledger/date'
import { Notes } from '@/features/ledger/Notes'
import { useLedgerForm } from '@/features/ledger/useLedger'
import { useMe } from '@/features/auth/useMe'
import { OwnRateForm } from '@/features/rates/OwnRateForm'
import { formatRate } from '@/features/rates/rate'
import { ProviderLink, RateLine } from '@/features/rates/RateLine'
import { deleteOwnRate, useOwnRates, useRates } from '@/features/rates/useRates'
import type { components } from '@/lib/api/schema'

function Rates({ me }: { me: components['schemas']['Me'] }) {
  const { t, i18n } = useTranslation()
  const today = todayIn(me.timezone)
  const { data: rates, isPending: ratesPending, isError: ratesError } = useRates(today)
  const { data: ownRates, isError: ownError } = useOwnRates()
  const { save, busy, message: deleteError } = useLedgerForm([])
  const [confirmDeleteId, setConfirmDeleteId] = useState<string>()
  const failed = ratesError || ownError
  const hasData = rates !== undefined || ownRates !== undefined

  function remove(id: string) {
    setConfirmDeleteId(undefined)
    void save(() => deleteOwnRate(id))
  }

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col gap-1">
        <BackLink to="/settings" />
        <h1 className="text-2xl font-bold tracking-tight">{t('rates.title')}</h1>
      </div>
      <Notes message={failed ? t(hasData ? 'errors.stale' : 'errors.unknown') : undefined} />

      <section aria-labelledby="today-rates" className="flex flex-col gap-2">
        <h2 id="today-rates" className="text-lg font-semibold">{t('rates.today')}</h2>
        {ratesPending && !rates && <ListSkeleton rows={3} />}
        {rates && rates.length === 0 && <p className="text-sm text-muted-foreground">{t('rates.noneYet')}</p>}
        {rates && rates.length > 0 && (
          <ul className="divide-y">
            {rates.map((rate) => (
              <li key={`${rate.from}-${rate.to}`} className="py-2 text-sm wrap-anywhere">
                <RateLine rate={rate} on={today} />
              </li>
            ))}
          </ul>
        )}
      </section>

      <Card className="mx-auto w-full max-w-sm">
        <CardHeader>
          <h2 className="text-lg font-semibold">{t('rates.addOwn')}</h2>
        </CardHeader>
        <CardContent>
          <OwnRateForm key={me.base_currency} me={me} rates={rates} />
        </CardContent>
      </Card>

      {ownRates && ownRates.length > 0 && (
        <section aria-labelledby="own-rates" className="flex flex-col gap-2">
          <h2 id="own-rates" className="text-lg font-semibold">{t('rates.ownTitle')}</h2>
          <Notes message={deleteError} />
          <ul className="divide-y">
            {ownRates.map((rate) => {
              const label = `1 ${rate.from} = ${formatRate(rate.rate, i18n.language)} ${rate.to} · ${formatDate(rate.date, i18n.language)}`
              return (
                <li key={rate.id} className="flex flex-col gap-2 py-2">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="min-w-0 text-sm wrap-anywhere">{label}</span>
                    {confirmDeleteId !== rate.id && (
                      <Button variant="outline" size="sm" aria-label={`${t('entry.delete')}: ${label}`} disabled={busy} onClick={() => setConfirmDeleteId(rate.id)}>
                        {t('entry.delete')}
                      </Button>
                    )}
                  </div>
                  {confirmDeleteId === rate.id && (
                    <ConfirmDeleteBox
                      prompt={t('rates.confirmDelete')}
                      confirmLabel={t('settings.confirmDeleteAction')}
                      cancelLabel={t('settings.cancel')}
                      busy={busy}
                      size="sm"
                      onConfirm={() => remove(rate.id)}
                      onCancel={() => setConfirmDeleteId(undefined)}
                    />
                  )}
                </li>
              )
            })}
          </ul>
        </section>
      )}

      <div>
        <ProviderLink />
      </div>
    </div>
  )
}

export default function RatesPage() {
  const { data: me } = useMe()
  return me ? <Rates me={me} /> : null
}
