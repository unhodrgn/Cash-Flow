import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { useMe } from '@/features/auth/useMe'
import { todayIn } from '@/features/ledger/date'
import { amountText, formatMoney, parseAmount } from '@/features/ledger/money'
import { nameOfCategory } from '@/features/ledger/names'
import { Notes } from '@/features/ledger/Notes'
import { useCategories, useLedgerForm } from '@/features/ledger/useLedger'
import { deleteBudget, upsertBudget, useBudgets } from '@/features/planning/usePlanning'
import { MonthPicker } from '@/features/reports/MonthPicker'
import { rangeOf } from '@/features/reports/months'
import { ReportTabs } from '@/features/reports/ReportTabs'
import { useMonth } from '@/features/reports/useReports'
import { currencies } from '@/i18n/options'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']

function barColor(status: Schemas['BudgetStatus']) {
  if (status === 'over') return 'bg-destructive'
  if (status === 'warning') return 'bg-amber-500'
  return 'bg-primary-text'
}

function Budgets({ me }: { me: Schemas['Me'] }) {
  const { t, i18n } = useTranslation()
  const today = todayIn(me.timezone)
  const picker = useMonth(today, true)
  const range = rangeOf(picker.month)
  const budgets = useBudgets(picker.month)
  const { data: categories, isError: categoriesError } = useCategories()
  const amountRef = useRef<HTMLInputElement>(null)

  const eligible = (categories ?? []).filter(
    (c) => c.kind === 'expense' && !c.parent_key && !c.archived && c.key !== 'uncategorised' && c.key !== 'fees_interest',
  )
  const [categoryKey, setCategoryKey] = useState('living')
  const [currency, setCurrency] = useState(me.base_currency)
  const [amount, setAmount] = useState('')
  const form = useLedgerForm(['category_key', 'currency', 'amount_minor'])
  const clearForm = useLedgerForm([])

  const eligibleKeys = new Set(eligible.map((c) => c.key))
  const selectedCategory = eligibleKeys.has(categoryKey) ? categoryKey : (eligible[0]?.key ?? '')
  const data = categories && budgets.data
  const errorMessage = !data
    ? budgets.isError || categoriesError
      ? t('errors.unknown')
      : undefined
    : budgets.isError || categoriesError
      ? t('errors.stale')
      : form.message || clearForm.message

  function startEdit(key: string, cur: string, currentBudget?: Schemas['Money'] | null) {
    setCategoryKey(key)
    setCurrency(cur)
    setAmount(currentBudget ? amountText(currentBudget.amount_minor, cur) : '')
    form.clear()
    amountRef.current?.focus()
  }

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    if (!selectedCategory) {
      form.reject({ category_key: 'required' })
      return
    }
    const minor = parseAmount(amount, currency)
    if (minor === null) {
      form.invalid('amount_minor')
      return
    }
    if (minor <= 0) {
      form.reject({ amount_minor: 'not_positive' })
      return
    }
    const saved = await form.save(() =>
      upsertBudget({ category_key: selectedCategory, currency, month: picker.month, amount_minor: minor }),
    )
    if (saved) setAmount('')
  }

  function clear(category_key: string, cur: string) {
    void clearForm.save(() => deleteBudget({ category_key, currency: cur, month: picker.month }))
  }

  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <h1 className="text-xl font-semibold">{t('nav.reports')}</h1>
      <ReportTabs />
      <MonthPicker {...picker} allowFuture />
      <Notes message={errorMessage} />

      <Card>
        <CardHeader>
          <h2 className="font-medium">{t('budgets.setBudget')}</h2>
        </CardHeader>
        <CardContent>
          <form onSubmit={submit} className="flex flex-col gap-3">
            <SelectField
              label={t('entry.fields.category')}
              value={selectedCategory}
              onChange={(e) => setCategoryKey(e.target.value)}
              options={eligible.map((c) => ({ value: c.key, label: nameOfCategory(t, categories ?? [], c.key) }))}
              error={form.fields.category_key}
            />
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <SelectField
                label={t('rates.currency')}
                value={currency}
                onChange={(e) => setCurrency(e.target.value)}
                options={currencies.map((c) => ({ value: c, label: c }))}
                error={form.fields.currency}
              />
              <Field
                ref={amountRef}
                label={t('budgets.amount')}
                inputMode="decimal"
                required
                value={amount}
                onChange={(e) => setAmount(e.target.value)}
                error={form.fields.amount_minor}
              />
            </div>
            <Button type="submit" disabled={form.busy || eligible.length === 0}>
              {t('budgets.save')}
            </Button>
          </form>
        </CardContent>
      </Card>

      {data && data.currencies.length === 0 && (
        <p className="text-muted-foreground">{t('budgets.noBudgets')}</p>
      )}

      {data && data.currencies.map((c) => {
        const overallPct = c.total_used_percent
        const overallStatus: Schemas['BudgetStatus'] =
          c.total_remaining && c.total_remaining.amount_minor < 0
            ? 'over'
            : overallPct !== null && overallPct !== undefined && overallPct >= 80
              ? 'warning'
              : 'ok'
        return (
          <section key={c.currency} className="flex flex-col gap-3">
            <h2 className="font-medium">{c.currency}</h2>
            <div className="flex flex-col gap-1 rounded-lg border p-3 text-sm tabular-nums">
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <span>{t('budgets.totalBudget')}: {formatMoney(c.total_budget, i18n.language)}</span>
                <span>{t('budgets.totalSpent')}: {formatMoney(c.total_spent, i18n.language)}</span>
              </div>
              {c.total_remaining && overallPct !== null && overallPct !== undefined && (
                <>
                  <div className="flex items-baseline justify-between gap-2">
                    <span className={c.total_remaining.amount_minor < 0 ? 'font-medium text-destructive' : ''}>
                      {c.total_remaining.amount_minor < 0
                        ? t('budgets.overBy', { amount: formatMoney({ amount_minor: -c.total_remaining.amount_minor, currency: c.currency }, i18n.language) })
                        : t('budgets.remaining', { amount: formatMoney(c.total_remaining, i18n.language) })}
                    </span>
                    <span>{overallPct}%</span>
                  </div>
                  <div className="h-2 w-full overflow-hidden rounded bg-muted">
                    <div
                      className={`h-full ${barColor(overallStatus)}`}
                      style={{ width: `${Math.min(Math.max(overallPct, 0), 100)}%` }}
                    />
                  </div>
                </>
              )}
            </div>

            <ul className="flex flex-col gap-3">
              {c.items.map((item) => {
                const name = nameOfCategory(t, categories!, item.category_key)
                const drillTo = `/entries?${new URLSearchParams({ category: item.category_key, currency: c.currency, ...range })}`
                return (
                  <li key={item.category_key} className="flex flex-col gap-2 rounded-lg border p-3">
                    <div className="flex flex-wrap items-baseline justify-between gap-2">
                      <span className="font-medium wrap-anywhere">{name}</span>
                      <span className="shrink-0 tabular-nums">
                        <Link to={drillTo} className="-my-2 inline-block py-2 underline">
                          {formatMoney(item.spent, i18n.language)}
                        </Link>
                        {item.budget && (
                          <span className="text-muted-foreground"> / {formatMoney(item.budget, i18n.language)}</span>
                        )}
                      </span>
                    </div>

                    {item.budget && item.remaining && item.used_percent !== null && item.used_percent !== undefined ? (
                      <>
                        <div className="flex flex-wrap items-baseline justify-between gap-2 text-sm tabular-nums">
                          <span className={item.remaining.amount_minor < 0 ? 'font-medium text-destructive' : 'text-muted-foreground'}>
                            {item.remaining.amount_minor < 0
                              ? t('budgets.overBy', { amount: formatMoney({ amount_minor: -item.remaining.amount_minor, currency: c.currency }, i18n.language) })
                              : t('budgets.remaining', { amount: formatMoney(item.remaining, i18n.language) })}
                          </span>
                          <span>{item.used_percent}%</span>
                        </div>
                        <div className="h-2 w-full overflow-hidden rounded bg-muted">
                          <div
                            data-bar
                            className={`h-full ${barColor(item.status)}`}
                            style={{ width: `${Math.min(Math.max(item.used_percent, 0), 100)}%` }}
                          />
                        </div>
                        <div className="flex flex-wrap items-center gap-2 pt-1">
                          {eligibleKeys.has(item.category_key) && (
                            <Button type="button" variant="outline" size="sm" onClick={() => startEdit(item.category_key, c.currency, item.budget)}>
                              {t('budgets.editBudget')}
                            </Button>
                          )}
                          <Button type="button" variant="ghost" size="sm" disabled={clearForm.busy} onClick={() => clear(item.category_key, c.currency)}>
                            {t('budgets.clearBudget')}
                          </Button>
                        </div>
                      </>
                    ) : (
                      <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
                        <span className="text-muted-foreground">{t('budgets.unbudgeted')}</span>
                        {eligibleKeys.has(item.category_key) && (
                          <Button type="button" variant="outline" size="sm" onClick={() => startEdit(item.category_key, c.currency)}>
                            {t('budgets.setBudget')}
                          </Button>
                        )}
                      </div>
                    )}

                    {item.children.length > 0 && (
                      <details>
                        <summary className="cursor-pointer py-1 text-sm text-muted-foreground">
                          {t('reports.inside', { name })}
                        </summary>
                        <ul className="flex flex-col gap-1 pt-2 pl-3 text-sm tabular-nums">
                          {item.children.map((child) => (
                            <li key={child.key} className="flex items-baseline justify-between gap-2">
                              <span className="wrap-anywhere">{nameOfCategory(t, categories!, child.key)}</span>
                              <Link
                                to={`/entries?${new URLSearchParams({ category: child.key, currency: c.currency, ...range })}`}
                                className="-my-0.5 shrink-0 py-0.5 underline"
                              >
                                {formatMoney(child.total, i18n.language)}
                              </Link>
                            </li>
                          ))}
                          {item.own.amount_minor !== 0 && (
                            <li className="flex items-baseline justify-between gap-2">
                              <span>{t('reports.noChild')}</span>
                              <span>{formatMoney(item.own, i18n.language)}</span>
                            </li>
                          )}
                        </ul>
                      </details>
                    )}
                  </li>
                )
              })}
            </ul>
          </section>
        )
      })}

      <p className="text-sm text-muted-foreground">{t('budgets.note')}</p>
    </div>
  )
}

export default function BudgetsPage() {
  const { data: me } = useMe()
  return me ? <Budgets me={me} /> : null
}
