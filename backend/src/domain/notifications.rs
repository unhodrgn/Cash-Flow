//! Pure in-app notification rules (decision 0009): structured translatable payloads,
//! stable deduplication keys, and trigger planners. No I/O, clock or randomness.

use serde::{Deserialize, Serialize};
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    Money,
    bills::{BillDueState, classify_due},
    budgets::BudgetStatus,
    splits::ProposedKind,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotificationPayload {
    BillDue {
        bill_id: Uuid,
        bill_name: String,
        due_on: Date,
        amount: Money,
        days_until_due: i32,
    },
    BillOverdue {
        bill_id: Uuid,
        bill_name: String,
        due_on: Date,
        amount: Money,
    },
    BudgetWarning {
        category_key: String,
        month: String,
        budget: Money,
        spent: Money,
        used_percent: i64,
    },
    BudgetExceeded {
        category_key: String,
        month: String,
        budget: Money,
        spent: Money,
        over: Money,
        used_percent: i64,
    },
    DailyReminder {
        date: Date,
    },
    SplitReceived {
        proposal_id: Uuid,
        version: i32,
        sender_name: String,
        proposed_kind: ProposedKind,
        description: String,
        amount: Money,
        occurred_on: Date,
    },
    SplitUpdated {
        proposal_id: Uuid,
        version: i32,
        sender_name: String,
        proposed_kind: ProposedKind,
        description: String,
        amount: Money,
        occurred_on: Date,
    },
    SplitVoided {
        proposal_id: Uuid,
        sender_name: String,
        description: String,
        amount: Money,
    },
}

impl NotificationPayload {
    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::BillDue { .. } => "bill_due",
            Self::BillOverdue { .. } => "bill_overdue",
            Self::BudgetWarning { .. } => "budget_warning",
            Self::BudgetExceeded { .. } => "budget_exceeded",
            Self::DailyReminder { .. } => "daily_reminder",
            Self::SplitReceived { .. } => "split_received",
            Self::SplitUpdated { .. } => "split_updated",
            Self::SplitVoided { .. } => "split_voided",
        }
    }

    pub fn dedupe_key(&self) -> String {
        match self {
            Self::BillDue {
                bill_id, due_on, ..
            } => format!("bill_due:{bill_id}:{due_on}"),
            Self::BillOverdue {
                bill_id, due_on, ..
            } => format!("bill_overdue:{bill_id}:{due_on}"),
            Self::BudgetWarning {
                category_key,
                month,
                budget,
                ..
            } => format!("budget_warning:{category_key}:{}:{month}", budget.currency),
            Self::BudgetExceeded {
                category_key,
                month,
                budget,
                ..
            } => format!("budget_exceeded:{category_key}:{}:{month}", budget.currency),
            Self::DailyReminder { date } => format!("daily_reminder:{date}"),
            Self::SplitReceived {
                proposal_id,
                version,
                ..
            } => format!("split_received:{proposal_id}:{version}"),
            Self::SplitUpdated {
                proposal_id,
                version,
                ..
            } => format!("split_updated:{proposal_id}:{version}"),
            Self::SplitVoided { proposal_id, .. } => format!("split_voided:{proposal_id}"),
        }
    }
}

/// Emits `BudgetExceeded` for `Over` (even when jumping straight from below 80%),
/// `BudgetWarning` for `Warning`, and `None` otherwise.
pub fn plan_budget_notification(
    month: &str,
    category_key: &str,
    budget: &Money,
    spent: &Money,
    status: BudgetStatus,
    used_percent: Option<i64>,
) -> Option<NotificationPayload> {
    let pct = used_percent?;
    match status {
        BudgetStatus::Over => Some(NotificationPayload::BudgetExceeded {
            category_key: category_key.into(),
            month: month.into(),
            budget: budget.clone(),
            spent: spent.clone(),
            over: Money {
                amount_minor: spent.amount_minor.saturating_sub(budget.amount_minor),
                currency: budget.currency.clone(),
            },
            used_percent: pct,
        }),
        BudgetStatus::Warning => Some(NotificationPayload::BudgetWarning {
            category_key: category_key.into(),
            month: month.into(),
            budget: budget.clone(),
            spent: spent.clone(),
            used_percent: pct,
        }),
        BudgetStatus::Ok | BudgetStatus::Unbudgeted => None,
    }
}

/// Emits `BillOverdue` when past due, `BillDue` when due today or within `remind_days_before`,
/// and `None` when paused or further in the future.
pub fn plan_bill_notification(
    bill_id: Uuid,
    bill_name: &str,
    amount: &Money,
    active: bool,
    next_due_on: Date,
    remind_days_before: i16,
    today: Date,
) -> Option<NotificationPayload> {
    let (days_until_due, state) = classify_due(active, next_due_on, remind_days_before, today);
    match state {
        BillDueState::Overdue => Some(NotificationPayload::BillOverdue {
            bill_id,
            bill_name: bill_name.into(),
            due_on: next_due_on,
            amount: amount.clone(),
        }),
        BillDueState::DueToday | BillDueState::DueSoon => Some(NotificationPayload::BillDue {
            bill_id,
            bill_name: bill_name.into(),
            due_on: next_due_on,
            amount: amount.clone(),
            days_until_due,
        }),
        BillDueState::Upcoming | BillDueState::Paused => None,
    }
}

/// Emits a daily reminder only when enabled, past the configured local hour, and no entry
/// exists yet for `today`.
pub fn plan_daily_reminder(
    enabled: bool,
    reminder_hour: i16,
    local_hour: i16,
    today: Date,
    has_entry_today: bool,
) -> Option<NotificationPayload> {
    (enabled && local_hour >= reminder_hour && !has_entry_today)
        .then_some(NotificationPayload::DailyReminder { date: today })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn krw(amount_minor: i64) -> Money {
        Money {
            amount_minor,
            currency: "KRW".into(),
        }
    }

    #[test]
    fn budget_jump_to_over_emits_exceeded_only() {
        assert_eq!(
            plan_budget_notification(
                "2026-03",
                "food",
                &krw(100),
                &krw(79),
                BudgetStatus::Ok,
                Some(79)
            ),
            None
        );
        assert_eq!(
            plan_budget_notification(
                "2026-03",
                "food",
                &krw(100),
                &krw(100),
                BudgetStatus::Warning,
                Some(100)
            ),
            Some(NotificationPayload::BudgetWarning {
                category_key: "food".into(),
                month: "2026-03".into(),
                budget: krw(100),
                spent: krw(100),
                used_percent: 100,
            })
        );
        assert_eq!(
            plan_budget_notification(
                "2026-03",
                "food",
                &krw(100),
                &krw(150),
                BudgetStatus::Over,
                Some(150)
            ),
            Some(NotificationPayload::BudgetExceeded {
                category_key: "food".into(),
                month: "2026-03".into(),
                budget: krw(100),
                spent: krw(150),
                over: krw(50),
                used_percent: 150,
            })
        );
        assert_eq!(
            plan_budget_notification(
                "2026-03",
                "food",
                &krw(0),
                &krw(50),
                BudgetStatus::Unbudgeted,
                None
            ),
            None
        );
    }

    #[test]
    fn bill_due_and_overdue_boundaries() {
        let id = Uuid::from_u128(1);
        let today = date!(2026 - 03 - 10);
        assert_eq!(
            plan_bill_notification(
                id,
                "Rent",
                &krw(500),
                false,
                date!(2026 - 03 - 01),
                3,
                today
            ),
            None
        );
        assert_eq!(
            plan_bill_notification(id, "Rent", &krw(500), true, date!(2026 - 03 - 14), 3, today),
            None
        );
        assert_eq!(
            plan_bill_notification(id, "Rent", &krw(500), true, date!(2026 - 03 - 13), 3, today),
            Some(NotificationPayload::BillDue {
                bill_id: id,
                bill_name: "Rent".into(),
                due_on: date!(2026 - 03 - 13),
                amount: krw(500),
                days_until_due: 3,
            })
        );
        assert_eq!(
            plan_bill_notification(id, "Rent", &krw(500), true, date!(2026 - 03 - 10), 0, today),
            Some(NotificationPayload::BillDue {
                bill_id: id,
                bill_name: "Rent".into(),
                due_on: date!(2026 - 03 - 10),
                amount: krw(500),
                days_until_due: 0,
            })
        );
        assert_eq!(
            plan_bill_notification(id, "Rent", &krw(500), true, date!(2026 - 03 - 09), 3, today),
            Some(NotificationPayload::BillOverdue {
                bill_id: id,
                bill_name: "Rent".into(),
                due_on: date!(2026 - 03 - 09),
                amount: krw(500),
            })
        );
    }

    #[test]
    fn daily_reminder_conditions() {
        let today = date!(2026 - 03 - 10);
        assert_eq!(plan_daily_reminder(false, 20, 21, today, false), None);
        assert_eq!(plan_daily_reminder(true, 20, 19, today, false), None);
        assert_eq!(plan_daily_reminder(true, 20, 20, today, true), None);
        assert_eq!(
            plan_daily_reminder(true, 20, 20, today, false),
            Some(NotificationPayload::DailyReminder { date: today })
        );
    }

    #[test]
    fn dedupe_keys_are_stable() {
        let id = Uuid::from_u128(42);
        let d = date!(2026 - 03 - 10);
        assert_eq!(
            NotificationPayload::BillDue {
                bill_id: id,
                bill_name: "Rent".into(),
                due_on: d,
                amount: krw(100),
                days_until_due: 1,
            }
            .dedupe_key(),
            format!("bill_due:{id}:2026-03-10")
        );
        assert_eq!(
            NotificationPayload::BillOverdue {
                bill_id: id,
                bill_name: "Rent".into(),
                due_on: d,
                amount: krw(100),
            }
            .dedupe_key(),
            format!("bill_overdue:{id}:2026-03-10")
        );
        assert_eq!(
            NotificationPayload::BudgetWarning {
                category_key: "living".into(),
                month: "2026-03".into(),
                budget: krw(100),
                spent: krw(80),
                used_percent: 80,
            }
            .dedupe_key(),
            "budget_warning:living:KRW:2026-03"
        );
        assert_eq!(
            NotificationPayload::BudgetExceeded {
                category_key: "living".into(),
                month: "2026-03".into(),
                budget: krw(100),
                spent: krw(120),
                over: krw(20),
                used_percent: 120,
            }
            .dedupe_key(),
            "budget_exceeded:living:KRW:2026-03"
        );
        assert_eq!(
            NotificationPayload::DailyReminder { date: d }.dedupe_key(),
            "daily_reminder:2026-03-10"
        );
        let received = NotificationPayload::SplitReceived {
            proposal_id: id,
            version: 1,
            sender_name: "Long".into(),
            proposed_kind: ProposedKind::ExpensePaidByFriend,
            description: "BBQ".into(),
            amount: krw(30_000),
            occurred_on: d,
        };
        assert_eq!(received.kind_str(), "split_received");
        assert_eq!(received.dedupe_key(), format!("split_received:{id}:1"));
        let updated = NotificationPayload::SplitUpdated {
            proposal_id: id,
            version: 2,
            sender_name: "Long".into(),
            proposed_kind: ProposedKind::ExpensePaidByFriend,
            description: "BBQ".into(),
            amount: krw(35_000),
            occurred_on: d,
        };
        assert_eq!(updated.kind_str(), "split_updated");
        assert_eq!(updated.dedupe_key(), format!("split_updated:{id}:2"));
        let voided = NotificationPayload::SplitVoided {
            proposal_id: id,
            sender_name: "Long".into(),
            description: "BBQ".into(),
            amount: krw(35_000),
        };
        assert_eq!(voided.kind_str(), "split_voided");
        assert_eq!(voided.dedupe_key(), format!("split_voided:{id}"));
    }
}
