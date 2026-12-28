import { ChevronLeft, ChevronRight } from 'lucide-react'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { ConfirmDeleteBox } from '@/components/ui/confirm-delete'
import { ReportSkeleton } from '@/components/ui/skeleton'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { useMe } from '@/features/auth/useMe'
import { formatDate, formatRange, todayIn } from '@/features/ledger/date'
import { amountText, formatMoney, parseAmount } from '@/features/ledger/money'
import { Notes } from '@/features/ledger/Notes'
import { useLedgerForm } from '@/features/ledger/useLedger'
import {
  createPlannedItem,
  deletePlannedItem,
  updatePlannedItem,
  useForecast,
  usePlannedItems,
} from '@/features/planning/usePlanning'
import { Converted } from '@/features/reports/Converted'
import { ForecastChart } from '@/features/reports/ForecastChart'
import { KpiCard } from '@/features/reports/KpiCard'
import { addMonths, monthName, rangeOf } from '@/features/reports/months'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { currencies } from '@/i18n/options'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']
type PlannedItem = Schemas['PlannedCashItemView']
type CurrencyForecast = Schemas['CurrencyForecast']
type ForecastDay = Schemas['ForecastDay']

const horizons = [30, 60, 90] as const
const directions: Schemas['PlannedDirection'][] = ['inflow', 'outflow']
const frequencies: Schemas['PlannedFrequency'][] = ['once', 'weekly', 'monthly', 'quarterly', 'yearly']

// Fixed UTC Sun..Sat reference week (2026-01-04 is Sunday).
const weekdayDates = Array.from({ length: 7 }, (_, i) => new Date(Date.UTC(2026, 0, 4 + i)))

function CalendarGrid({
  currency,
  from,
  to,
  activeMonth,
  onChangeMonth,
  selectedDate,
  onSelectDate,
}: {
  currency: CurrencyForecast
  from: string
  to: string
  activeMonth: string
  onChangeMonth: (month: string) => void
  selectedDate: string | null
  onSelectDate: (iso: string | null) => void
}) {
  const { t, i18n } = useTranslation()
  const fromMonth = from.slice(0, 7)
  const toMonth = to.slice(0, 7)
  const monthBounds = rangeOf(activeMonth)
  const firstDay = new Date(`${monthBounds.from}T00:00:00Z`)
  const lastDayNum = Number(monthBounds.to.slice(8, 10))
  const leadingEmpty = firstDay.getUTCDay()
  const dayByIso = new Map<string, ForecastDay>(currency.days.map((d) => [d.date, d]))

  // Carry end-of-day cash forward so event-free days while overdrawn stay highlighted.
  let running = currency.opening_cash.amount_minor
  let cursor = 0
  while (cursor < currency.days.length && currency.days[cursor].date < monthBounds.from) {
    running = currency.days[cursor].closing_cash.amount_minor
    cursor += 1
  }
  const dayCells: {
    dayNum: number
    iso: string
    inRange: boolean
    info: ForecastDay | undefined
    isShortfall: boolean
  }[] = []
  for (let dayNum = 1; dayNum <= lastDayNum; dayNum += 1) {
    const iso = `${activeMonth}-${String(dayNum).padStart(2, '0')}`
    const info = dayByIso.get(iso)
    if (cursor < currency.days.length && currency.days[cursor].date === iso) {
      running = currency.days[cursor].closing_cash.amount_minor
      cursor += 1
    }
    const inRange = iso >= from && iso <= to
    dayCells.push({ dayNum, iso, inRange, info, isShortfall: inRange && running < 0 })
  }

  const weekdays = weekdayDates.map((d) =>
    new Intl.DateTimeFormat(i18n.language, { weekday: 'short', timeZone: 'UTC' }).format(d),
  )

  return (
    <Card>
      <CardHeader className="flex flex-row items-center justify-between gap-2 pb-2">
        <h2 className="text-lg font-semibold">{t('forecast.calendarTitle')}</h2>
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={activeMonth <= fromMonth}
            aria-label={t('forecast.prevMonth')}
            onClick={() => onChangeMonth(addMonths(activeMonth, -1))}
          >
            <ChevronLeft aria-hidden className="size-4" />
          </Button>
          <span className="min-w-24 text-center text-sm font-medium">
            {monthName(activeMonth, i18n.language)}
          </span>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={activeMonth >= toMonth}
            aria-label={t('forecast.nextMonth')}
            onClick={() => onChangeMonth(addMonths(activeMonth, 1))}
          >
            <ChevronRight aria-hidden className="size-4" />
          </Button>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-2">
        <div className="grid grid-cols-7 gap-1 text-center text-xs text-muted-foreground">
          {weekdays.map((label, i) => (
            <div key={i} className="py-1 font-medium">{label}</div>
          ))}
        </div>
        <div className="grid grid-cols-7 gap-1">
          {Array.from({ length: leadingEmpty }, (_, i) => (
            <div key={`pad-${i}`} aria-hidden="true" />
          ))}
          {dayCells.map(({ dayNum, iso, inRange, info, isShortfall }) => {
            const hasInflow = !!info?.events.some((ev) => ev.direction === 'inflow')
            const hasOutflow = !!info?.events.some((ev) => ev.direction === 'outflow')
            const isSelected = selectedDate === iso

            return (
              <button
                key={iso}
                type="button"
                disabled={!inRange}
                aria-label={formatDate(iso, i18n.language)}
                aria-pressed={isSelected}
                onClick={() => onSelectDate(isSelected ? null : iso)}
                className={[
                  'press flex h-11 flex-col items-center justify-center gap-1 rounded-md border text-xs tabular-nums',
                  !inRange
                    ? 'cursor-default border-transparent text-muted-foreground/40'
                    : isSelected
                      ? 'border-primary-text bg-primary text-primary-foreground'
                      : isShortfall
                        ? 'border-destructive bg-destructive/10 text-destructive hover:bg-destructive/15'
                        : 'border-transparent hover:bg-muted',
                ].join(' ')}
              >
                <span>{dayNum}</span>
                {inRange && (hasInflow || hasOutflow) && (
                  <span className="flex items-center gap-1" aria-hidden="true">
                    {hasInflow && (
                      <span
                        className={`size-1.5 rounded-full ${isSelected ? 'bg-primary-foreground' : 'bg-primary-text'}`}
                      />
                    )}
                    {hasOutflow && (
                      <span
                        className={`size-1.5 rounded-full ${isSelected ? 'bg-primary-foreground/80' : 'bg-destructive'}`}
                      />
                    )}
                  </span>
                )}
              </button>
            )
          })}
        </div>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t pt-2 text-xs text-muted-foreground">
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden className="size-2 rounded-full bg-primary-text" />
            {t('forecast.directions.inflow')}
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden className="size-2 rounded-full bg-destructive" />
            {t('forecast.directions.outflow')}
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden className="size-3 rounded-sm border border-destructive bg-destructive/10" />
            {t('forecast.shortfallLegend')}
          </span>
        </div>
      </CardContent>
    </Card>
  )
}

function PlannedItemForm({
  me,
  item,
  onDone,
}: {
  me: Schemas['Me']
  item?: PlannedItem
  onDone: () => void
}) {
  const { t } = useTranslation()
  const today = todayIn(me.timezone)
  const [name, setName] = useState(item?.name ?? '')
  const [direction, setDirection] = useState<Schemas['PlannedDirection']>(item?.direction ?? 'inflow')
  const [currency, setCurrency] = useState(item?.amount.currency ?? me.base_currency)
  const [amount, setAmount] = useState(item ? amountText(item.amount.amount_minor, item.amount.currency) : '')
  const [frequency, setFrequency] = useState<Schemas['PlannedFrequency']>(item?.frequency ?? 'monthly')
  const [nextOn, setNextOn] = useState(item?.next_on ?? today)
  const [dueDay, setDueDay] = useState(item && item.frequency !== 'once' ? String(item.due_day) : '')
  const [endsOn, setEndsOn] = useState(item?.ends_on ?? '')
  const [note, setNote] = useState(item?.note ?? '')

  const form = useLedgerForm([
    'name',
    'direction',
    'currency',
    'amount_minor',
    'frequency',
    'next_on',
    'due_day',
    'ends_on',
    'note',
  ])

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    const minor = parseAmount(amount, currency)
    if (minor === null) {
      form.invalid('amount_minor')
      return
    }
    if (minor <= 0) {
      form.reject({ amount_minor: 'not_positive' })
      return
    }
    const isOnce = frequency === 'once'
    const parsedDueDay = !isOnce && dueDay.trim() ? Number(dueDay) : null
    if (parsedDueDay !== null && (!Number.isInteger(parsedDueDay) || parsedDueDay < 1 || parsedDueDay > 31)) {
      form.invalid('due_day')
      return
    }
    const base: Schemas['CreatePlannedItem'] = {
      name,
      direction,
      amount_minor: minor,
      currency,
      frequency,
      due_day: isOnce ? null : parsedDueDay,
      next_on: nextOn,
      ends_on: isOnce ? null : (endsOn.trim() || null),
      note: note.trim() || null,
    }
    const saved = await form.save(() =>
      item ? updatePlannedItem(item.id, { ...base, active: item.active }) : createPlannedItem(base),
    )
    if (saved) onDone()
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-3 rounded-xl bg-muted/30 p-3 shadow-soft">
      <h3 className="font-medium">{item ? t('forecast.editPlanned') : t('forecast.addPlanned')}</h3>
      <Field
        label={t('bills.name')}
        required
        maxLength={50}
        value={name}
        onChange={(e) => setName(e.target.value)}
        error={form.fields.name}
      />
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <SelectField
          label={t('forecast.direction')}
          value={direction}
          onChange={(e) => setDirection(e.target.value as Schemas['PlannedDirection'])}
          options={directions.map((d) => ({ value: d, label: t(`forecast.directions.${d}`) }))}
          error={form.fields.direction}
        />
        <SelectField
          label={t('bills.currency')}
          value={currency}
          onChange={(e) => setCurrency(e.target.value)}
          options={currencies.map((c) => ({ value: c, label: c }))}
          error={form.fields.currency}
        />
        <Field
          label={t('bills.amount')}
          inputMode="decimal"
          required
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
          error={form.fields.amount_minor}
        />
      </div>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <SelectField
          label={t('bills.frequency')}
          value={frequency}
          onChange={(e) => setFrequency(e.target.value as Schemas['PlannedFrequency'])}
          options={frequencies.map((f) => ({ value: f, label: t(`forecast.frequencies.${f}`) }))}
          error={form.fields.frequency}
        />
        <Field
          label={t('forecast.nextOn')}
          type="date"
          required
          value={nextOn}
          onChange={(e) => setNextOn(e.target.value)}
          error={form.fields.next_on}
        />
      </div>
      {frequency !== 'once' && (
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field
            label={t('forecast.dueDay')}
            inputMode="numeric"
            value={dueDay}
            onChange={(e) => setDueDay(e.target.value)}
            error={form.fields.due_day}
          />
          <Field
            label={t('forecast.endsOn')}
            type="date"
            value={endsOn}
            onChange={(e) => setEndsOn(e.target.value)}
            error={form.fields.ends_on}
          />
        </div>
      )}
      <Field
        label={t('forecast.note')}
        maxLength={200}
        value={note}
        onChange={(e) => setNote(e.target.value)}
        error={form.fields.note}
      />
      <Notes message={form.message} />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="lg" disabled={form.busy}>{t('settings.save')}</Button>
        <Button type="button" variant="outline" size="lg" onClick={onDone}>{t('budgets.cancel')}</Button>
      </div>
    </form>
  )
}

function Forecast({ me }: { me: Schemas['Me'] }) {
  const { t, i18n } = useTranslation()
  const [days, setDays] = useState<number>(30)
  const [currencyCursor, setCurrencyCursor] = useState<string | null>(null)
  const [monthCursor, setMonthCursor] = useState<string | null>(null)
  const [selectedDate, setSelectedDate] = useState<string | null>(null)
  const [adding, setAdding] = useState(false)
  const [editingId, setEditingId] = useState<string>()
  const [confirmDeleteId, setConfirmDeleteId] = useState<string>()

  const forecast = useForecast(days)
  const planned = usePlannedItems()
  const action = useLedgerForm([])

  const report = forecast.data
  const failed = forecast.isError || planned.isError
  const hasAll = !!report && !!planned.data

  const activeCurrency = report?.currencies.find((c) => c.currency === currencyCursor) ?? report?.currencies[0]
  const fromMonth = report?.from.slice(0, 7) ?? ''
  const toMonth = report?.to.slice(0, 7) ?? ''
  const activeMonth =
    monthCursor && monthCursor >= fromMonth && monthCursor <= toMonth ? monthCursor : fromMonth
  const activeDate =
    selectedDate && report && selectedDate >= report.from && selectedDate <= report.to
      ? selectedDate
      : null

  const shortfallCurrencies = report?.currencies.filter((c) => !!c.first_shortfall_on) ?? []
  const hasShortfall = !!report?.converted?.first_shortfall_on || shortfallCurrencies.length > 0
  const hasForeignCurrency = !!report?.currencies.some((c) => c.currency !== me.base_currency)

  const timelineDays = activeCurrency
    ? activeDate
      ? activeCurrency.days.filter((d) => d.date === activeDate)
      : activeCurrency.days
    : []

  const activePlanned = planned.data?.filter((item) => item.active) ?? []
  const pausedPlanned = planned.data?.filter((item) => !item.active) ?? []

  function toggleActive(item: PlannedItem) {
    void action.save(() =>
      updatePlannedItem(item.id, {
        name: item.name,
        direction: item.direction,
        amount_minor: item.amount.amount_minor,
        currency: item.amount.currency,
        frequency: item.frequency,
        due_day: item.due_day,
        next_on: item.next_on,
        ends_on: item.ends_on ?? null,
        active: !item.active,
        note: item.note ?? null,
      }),
    )
  }

  function removeItem(item: PlannedItem) {
    setConfirmDeleteId(undefined)
    void action.save(() => deletePlannedItem(item.id))
  }

  function renderPlannedItem(item: PlannedItem) {
    if (editingId === item.id) {
      return (
        <li key={item.id}>
          <PlannedItemForm me={me} item={item} onDone={() => setEditingId(undefined)} />
        </li>
      )
    }
    const isInflow = item.direction === 'inflow'
    return (
      <li key={item.id} className="flex flex-col gap-2 py-3">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-medium wrap-anywhere">{item.name}</span>
              <span
                className={`rounded-full px-2 py-0.5 text-xs font-medium ${
                  isInflow
                    ? 'bg-primary-soft text-primary-text'
                    : 'bg-negative-soft text-destructive'
                }`}
              >
                {t(`forecast.directions.${item.direction}`)}
              </span>
            </div>
            <p className="text-sm text-muted-foreground">
              {t(`forecast.frequencies.${item.frequency}`)}
              {' · '}
              {formatDate(item.next_on, i18n.language)}
              {item.ends_on ? ` – ${formatDate(item.ends_on, i18n.language)}` : ''}
            </p>
            {item.note && <p className="text-xs text-muted-foreground wrap-anywhere">{item.note}</p>}
          </div>
          <span
            className={`shrink-0 font-medium tabular-nums ${
              isInflow ? 'text-primary-text' : ''
            }`}
          >
            {isInflow
              ? formatMoney(item.amount, i18n.language, true)
              : formatMoney({ ...item.amount, amount_minor: -item.amount.amount_minor }, i18n.language)}
          </span>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" size="sm" onClick={() => setEditingId(item.id)}>
            {t('bills.edit')}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={action.busy}
            onClick={() => toggleActive(item)}
          >
            {item.active ? t('bills.pause') : t('bills.resume')}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={action.busy}
            onClick={() => setConfirmDeleteId(item.id)}
          >
            {t('entry.delete')}
          </Button>
        </div>
        {confirmDeleteId === item.id && (
          <ConfirmDeleteBox
            prompt={t('forecast.confirmDelete')}
            confirmLabel={t('settings.confirmDeleteAction')}
            cancelLabel={t('settings.cancel')}
            busy={action.busy}
            size="sm"
            onConfirm={() => removeItem(item)}
            onCancel={() => setConfirmDeleteId(undefined)}
          />
        )}
      </li>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-2xl font-bold tracking-tight">{t('nav.reports')}</h1>
        <div className="flex flex-wrap gap-2" role="group" aria-label={t('forecast.title')}>
          {horizons.map((h) => (
            <Button
              key={h}
              type="button"
              size="sm"
              variant={days === h ? 'default' : 'outline'}
              aria-pressed={days === h}
              onClick={() => setDays(h)}
            >
              {t('forecast.rangeDays', { days: h })}
            </Button>
          ))}
        </div>
      </div>
      <ReportTabs />

      <div className="flex flex-wrap items-center justify-between gap-2">
        {report ? (
          <p className="text-sm text-muted-foreground">
            {formatRange(report.from, report.to, i18n.language)}
          </p>
        ) : <span />}
        <Link to="/bills" className="text-sm text-muted-foreground underline">
          {t('bills.manageAll')}
        </Link>
      </div>

      <Notes message={failed ? t(hasAll ? 'errors.stale' : 'errors.unknown') : action.message} />
      {!report && !forecast.isError && forecast.isPending && <ReportSkeleton />}

      {report && hasShortfall && (
        <div
          role="alert"
          className="flex flex-col gap-1 rounded-xl border border-destructive/40 bg-destructive/10 p-3 text-sm text-destructive"
        >
          <p className="font-semibold">{t('forecast.shortfallTitle')}</p>
          {report.converted?.first_shortfall_on && (
            <p>
              {t('forecast.shortfallConverted', {
                date: formatDate(report.converted.first_shortfall_on, i18n.language),
                amount: formatMoney(report.converted.lowest_cash, i18n.language),
              })}
            </p>
          )}
          {shortfallCurrencies.map((c) => (
            <p key={c.currency}>
              {t('forecast.shortfallLine', {
                currency: c.currency,
                date: formatDate(c.first_shortfall_on!, i18n.language),
                amount: formatMoney(c.lowest_cash, i18n.language),
              })}
            </p>
          ))}
        </div>
      )}

      {report && hasForeignCurrency && (
        <Converted
          title={t('reports.totalInCurrency', { currency: me.base_currency })}
          rates={report.converted ? report.converted.rates.map((rate) => ({ rate, on: report.from })) : null}
        >
          {report.converted && (
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
              <KpiCard
                label={t('reports.opening')}
                value={formatMoney(report.converted.opening_cash, i18n.language)}
              />
              <KpiCard
                label={t('reports.totalIn')}
                value={formatMoney(report.converted.total_inflow, i18n.language, true)}
                tone="positive"
              />
              <KpiCard
                label={t('reports.totalOut')}
                value={formatMoney(report.converted.total_outflow, i18n.language)}
              />
              <KpiCard
                label={t('forecast.lowestCash')}
                value={formatMoney(report.converted.lowest_cash, i18n.language)}
                sub={formatDate(report.converted.lowest_on, i18n.language)}
                tone={report.converted.lowest_cash.amount_minor < 0 ? 'negative' : 'neutral'}
              />
              <KpiCard
                label={t('reports.closing')}
                value={formatMoney(report.converted.closing_cash, i18n.language)}
                tone={report.converted.closing_cash.amount_minor < 0 ? 'negative' : 'neutral'}
              />
            </div>
          )}
        </Converted>
      )}

      {report && report.currencies.length === 0 && (
        <p className="text-muted-foreground">{t('forecast.empty')}</p>
      )}

      {report && activeCurrency && (
        <>
          {report.currencies.length > 1 && (
            <div className="flex flex-wrap gap-2">
              {report.currencies.map((c) => (
                <Button
                  key={c.currency}
                  type="button"
                  size="sm"
                  variant={activeCurrency.currency === c.currency ? 'default' : 'outline'}
                  aria-pressed={activeCurrency.currency === c.currency}
                  onClick={() => setCurrencyCursor(c.currency)}
                >
                  {c.currency}
                </Button>
              ))}
            </div>
          )}

          <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
            <KpiCard
              label={t('reports.opening')}
              value={formatMoney(activeCurrency.opening_cash, i18n.language)}
            />
            <KpiCard
              label={t('reports.totalIn')}
              value={formatMoney(activeCurrency.total_inflow, i18n.language, true)}
              tone="positive"
            />
            <KpiCard
              label={t('reports.totalOut')}
              value={formatMoney(activeCurrency.total_outflow, i18n.language)}
            />
            <KpiCard
              label={t('forecast.lowestCash')}
              value={formatMoney(activeCurrency.lowest_cash, i18n.language)}
              sub={formatDate(activeCurrency.lowest_on, i18n.language)}
              tone={activeCurrency.lowest_cash.amount_minor < 0 ? 'negative' : 'neutral'}
            />
            <KpiCard
              label={t('reports.closing')}
              value={formatMoney(activeCurrency.closing_cash, i18n.language)}
              tone={activeCurrency.closing_cash.amount_minor < 0 ? 'negative' : 'neutral'}
            />
          </div>

          <ForecastChart
            currency={activeCurrency}
            from={report.from}
            to={report.to}
            selectedDate={activeDate}
            onSelectDate={setSelectedDate}
          />

          <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[340px_1fr]">
            <CalendarGrid
              currency={activeCurrency}
              from={report.from}
              to={report.to}
              activeMonth={activeMonth}
              onChangeMonth={setMonthCursor}
              selectedDate={activeDate}
              onSelectDate={setSelectedDate}
            />

            <Card>
              <CardContent className="flex flex-col gap-3">
                {activeDate && (
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl bg-muted px-4 py-2 text-sm">
                    <span>
                      {t('forecast.filteringDate', { date: formatDate(activeDate, i18n.language) })}
                    </span>
                    <Button type="button" variant="ghost" size="sm" onClick={() => setSelectedDate(null)}>
                      {t('forecast.showAll')}
                    </Button>
                  </div>
                )}

                {timelineDays.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {activeDate ? t('forecast.noEventsOnDate') : t('forecast.noEvents')}
                  </p>
                ) : (
                  <ul className="divide-y">
                    {timelineDays.map((day) => (
                      <li key={day.date} className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0">
                        <div className="flex flex-wrap items-baseline justify-between gap-2 border-b pb-2">
                          <span className="font-medium">{formatDate(day.date, i18n.language)}</span>
                          <span
                            className={`text-sm font-medium tabular-nums ${
                              day.closing_cash.amount_minor < 0 ? 'text-destructive' : ''
                            }`}
                          >
                            {t('forecast.endOfDayCash')}: {formatMoney(day.closing_cash, i18n.language)}
                          </span>
                        </div>
                        <ul className="flex flex-col gap-2">
                          {day.events.map((ev, idx) => {
                            const isInflow = ev.direction === 'inflow'
                            return (
                              <li
                                key={`${ev.source}-${ev.source_id}-${idx}`}
                                className="flex items-start justify-between gap-3 text-sm"
                              >
                                <div className="min-w-0">
                                  <div className="flex flex-wrap items-center gap-1.5">
                                    <span className={`font-medium wrap-anywhere ${ev.affects_cash ? '' : 'text-muted-foreground'}`}>
                                      {ev.name}
                                    </span>
                                    <span className="rounded-full bg-muted px-2 py-0.5 text-xs text-muted-foreground">
                                      {t(`forecast.sources.${ev.source}`)}
                                    </span>
                                    {ev.overdue && ev.original_due_on && (
                                      <span className="rounded-full bg-negative-soft px-2 py-0.5 text-xs font-medium text-destructive">
                                        {t('forecast.overdueFrom', {
                                          date: formatDate(ev.original_due_on, i18n.language),
                                        })}
                                      </span>
                                    )}
                                    {!ev.affects_cash && (
                                      <span className="rounded-full bg-warning-soft px-2 py-0.5 text-xs font-medium text-warning-text">
                                        {t('forecast.nonCashBadge')}
                                      </span>
                                    )}
                                  </div>
                                  {(ev.account_name || ev.note) && (
                                    <p className="text-xs text-muted-foreground wrap-anywhere">
                                      {[ev.account_name, ev.note].filter(Boolean).join(' · ')}
                                    </p>
                                  )}
                                </div>
                                <span
                                  className={`shrink-0 font-medium tabular-nums ${
                                    !ev.affects_cash
                                      ? 'text-muted-foreground line-through'
                                      : isInflow
                                        ? 'text-primary-text'
                                        : 'text-destructive'
                                  }`}
                                >
                                  {isInflow
                                    ? formatMoney(ev.amount, i18n.language, true)
                                    : formatMoney({ ...ev.amount, amount_minor: -ev.amount.amount_minor }, i18n.language)}
                                </span>
                              </li>
                            )
                          })}
                        </ul>
                      </li>
                    ))}
                  </ul>
                )}
              </CardContent>
            </Card>
          </div>
        </>
      )}

      <Card>
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2">
          <h2 className="text-lg font-semibold">{t('forecast.plannedTitle')}</h2>
          <Button type="button" size="sm" onClick={() => setAdding((v) => !v)}>
            {t('forecast.addPlanned')}
          </Button>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          {adding && <PlannedItemForm me={me} onDone={() => setAdding(false)} />}

          {planned.data && planned.data.length === 0 && !adding && (
            <p className="text-sm text-muted-foreground">{t('forecast.plannedEmpty')}</p>
          )}

          {activePlanned.length > 0 && (
            <ul className="divide-y">{activePlanned.map(renderPlannedItem)}</ul>
          )}

          {pausedPlanned.length > 0 && (
            <details>
              <summary className="text-sm font-medium">
                {t('forecast.pausedSection')}
              </summary>
              <ul className="divide-y">{pausedPlanned.map(renderPlannedItem)}</ul>
            </details>
          )}
        </CardContent>
      </Card>
    </div>
  )
}

export default function ForecastPage() {
  const { data: me } = useMe()
  return me ? <Forecast me={me} /> : null
}
