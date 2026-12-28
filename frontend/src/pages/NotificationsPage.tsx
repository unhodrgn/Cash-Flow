import { useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link, useNavigate } from 'react-router'
import { Button } from '@/components/ui/button'
import { ListSkeleton } from '@/components/ui/skeleton'
import { useMe } from '@/features/auth/useMe'
import { formatDate, todayIn } from '@/features/ledger/date'
import { formatMoney } from '@/features/ledger/money'
import { nameOfCategory } from '@/features/ledger/names'
import { Notes } from '@/features/ledger/Notes'
import { useCategories } from '@/features/ledger/useLedger'
import {
  markAllNotificationsRead,
  markNotificationRead,
  useNotifications,
} from '@/features/notifications/useNotifications'
import { monthName } from '@/features/reports/months'
import type { components } from '@/lib/api/schema'

type NotificationView = components['schemas']['NotificationView']
type Payload = NotificationView['payload']
type Category = components['schemas']['Category']

const MS_PER_DAY = 86_400_000

function daysBetween(fromIso: string, toIso: string): number {
  return Math.round((Date.parse(`${toIso}T00:00:00Z`) - Date.parse(`${fromIso}T00:00:00Z`)) / MS_PER_DAY)
}

function targetPath(payload: Payload): string {
  switch (payload.kind) {
    case 'bill_due':
    case 'bill_overdue':
      return '/bills'
    case 'budget_warning':
    case 'budget_exceeded':
      return `/reports/budgets?month=${encodeURIComponent(payload.month)}`
    case 'daily_reminder':
      return '/'
    case 'split_received':
    case 'split_updated':
    case 'split_voided':
      return '/splits'
  }
}

export default function NotificationsPage() {
  const { t, i18n } = useTranslation()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { data: me } = useMe()
  const notifications = useNotifications()
  const { data: categories } = useCategories()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()

  if (!me) return null

  const today = todayIn(me.timezone)
  const items = notifications.data?.items ?? []
  const unreadCount = notifications.data?.unread_count ?? 0

  function renderText(payload: Payload): string {
    const cats: Category[] = categories ?? []
    switch (payload.kind) {
      case 'bill_due': {
        const days = daysBetween(today, payload.due_on)
        if (days < 0) {
          return t('notifications.billOverdue', {
            name: payload.bill_name,
            amount: formatMoney(payload.amount, i18n.language),
            date: formatDate(payload.due_on, i18n.language),
          })
        }
        return days === 0
          ? t('notifications.billDueToday', {
              name: payload.bill_name,
              amount: formatMoney(payload.amount, i18n.language),
            })
          : t('notifications.billDueSoon', {
              name: payload.bill_name,
              amount: formatMoney(payload.amount, i18n.language),
              days,
              date: formatDate(payload.due_on, i18n.language),
            })
      }
      case 'bill_overdue':
        return t('notifications.billOverdue', {
          name: payload.bill_name,
          amount: formatMoney(payload.amount, i18n.language),
          date: formatDate(payload.due_on, i18n.language),
        })
      case 'budget_warning':
        return t('notifications.budgetWarning', {
          category: nameOfCategory(t, cats, payload.category_key),
          percent: payload.used_percent,
          month: monthName(payload.month, i18n.language),
          spent: formatMoney(payload.spent, i18n.language),
          budget: formatMoney(payload.budget, i18n.language),
        })
      case 'budget_exceeded':
        return t('notifications.budgetExceeded', {
          category: nameOfCategory(t, cats, payload.category_key),
          month: monthName(payload.month, i18n.language),
          over: formatMoney(payload.over, i18n.language),
          spent: formatMoney(payload.spent, i18n.language),
          budget: formatMoney(payload.budget, i18n.language),
        })
      case 'daily_reminder':
        return t('notifications.dailyReminder', {
          date: formatDate(payload.date, i18n.language),
        })
      case 'split_received':
        return t('notifications.splitReceived', {
          sender: payload.sender_name,
          kind: t(`splits.kinds.${payload.proposed_kind}`),
          description: payload.description || t(`splits.kinds.${payload.proposed_kind}`),
          amount: formatMoney(payload.amount, i18n.language),
        })
      case 'split_updated':
        return t('notifications.splitUpdated', {
          sender: payload.sender_name,
          kind: t(`splits.kinds.${payload.proposed_kind}`),
          description: payload.description || t(`splits.kinds.${payload.proposed_kind}`),
          amount: formatMoney(payload.amount, i18n.language),
        })
      case 'split_voided':
        return t('notifications.splitVoided', {
          sender: payload.sender_name,
          description: payload.description,
          amount: formatMoney(payload.amount, i18n.language),
        })
    }
  }

  async function refresh() {
    await queryClient.invalidateQueries({ queryKey: ['ledger', me?.id, 'notifications'] })
  }

  async function openItem(item: NotificationView) {
    setError(undefined)
    const to = targetPath(item.payload)
    if (!item.read_at) {
      setBusy(true)
      try {
        const { error: err } = await markNotificationRead(item.id)
        if (err) {
          setError(t('errors.unknown'))
          return
        }
        await refresh()
      } catch {
        setError(t('errors.unknown'))
        return
      } finally {
        setBusy(false)
      }
    }
    void navigate(to)
  }

  async function markAll() {
    setBusy(true)
    setError(undefined)
    try {
      const { data, error: err } = await markAllNotificationsRead()
      if (!data || err) {
        setError(t('errors.unknown'))
        return
      }
      await refresh()
    } catch {
      setError(t('errors.unknown'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="mx-auto flex max-w-xl flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-2xl font-bold tracking-tight">{t('notifications.title')}</h1>
        <Button type="button" variant="outline" size="sm" disabled={busy || unreadCount === 0} onClick={() => void markAll()}>
          {t('notifications.markAllRead')}
        </Button>
      </div>

      <Notes message={error ?? (notifications.isError ? t(notifications.data ? 'errors.stale' : 'errors.unknown') : undefined)} />

      {notifications.isPending && !notifications.data && <ListSkeleton rows={4} />}
      {notifications.data && items.length === 0 && (
        <p className="text-muted-foreground">{t('notifications.empty')}</p>
      )}

      {items.length > 0 && (
        <ul className="-mx-3 flex flex-col gap-1">
          {items.map((item) => {
            const unread = !item.read_at
            return (
              <li key={item.id}>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void openItem(item)}
                  className={`press flex w-full items-start gap-3 rounded-xl p-3 text-left hover:bg-muted/60 ${
                    unread ? 'bg-muted/40 font-medium' : 'text-muted-foreground'
                  }`}
                >
                  <span
                    aria-hidden
                    className={`mt-1.5 size-2 shrink-0 rounded-full ${unread ? 'bg-primary-text' : 'bg-transparent'}`}
                  />
                  <span className="min-w-0 flex-1 wrap-anywhere text-sm">{renderText(item.payload)}</span>
                </button>
              </li>
            )
          })}
        </ul>
      )}

      <Link to="/settings" className="self-start text-sm underline">
        {t('notifications.reminderSettingsLink')}
      </Link>
    </div>
  )
}
