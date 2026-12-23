//! Pure monthly budget rules (decision 0009): month parsing and threshold evaluation.
//! No I/O, clock or randomness.

use serde::{Deserialize, Serialize};
use time::{Date, Month};
use utoipa::ToSchema;

/// Evaluation status for a single category budget or unbudgeted spending row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BudgetStatus {
    Ok,
    Warning,
    Over,
    Unbudgeted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetEvaluation {
    pub remaining_minor: Option<i64>,
    pub used_percent: Option<i64>,
    pub status: BudgetStatus,
}

/// Strictly parses `YYYY-MM` (year `1900..=2100`, month `01..=12`) into the first day of that month.
pub fn parse_month(value: &str) -> Option<Date> {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return None;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit) || !bytes[5..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let year: i32 = value[..4].parse().ok()?;
    if !(1900..=2100).contains(&year) {
        return None;
    }
    let month_num: u8 = value[5..].parse().ok()?;
    let month = Month::try_from(month_num).ok()?;
    Date::from_calendar_date(year, month, 1).ok()
}

/// Returns `(first_day, last_day)` inclusive for a month starting on `first_day`.
pub fn month_bounds(first_day: Date) -> (Date, Date) {
    let last_day = first_day.month().length(first_day.year());
    let end = Date::from_calendar_date(first_day.year(), first_day.month(), last_day)
        .expect("valid end of month");
    (first_day, end)
}

pub fn format_month(date: Date) -> String {
    format!("{:04}-{:02}", date.year(), u8::from(date.month()))
}

/// Evaluates spending against an optional budget using `i128` integer cross-multiplication.
/// Exact 100% (`spent == budget`) stays `Warning`; strictly exceeding (`spent > budget`) is `Over`.
pub fn evaluate_budget(budget_minor: Option<i64>, spent_minor: i64) -> BudgetEvaluation {
    let Some(budget) = budget_minor.filter(|&b| b > 0) else {
        return BudgetEvaluation {
            remaining_minor: None,
            used_percent: None,
            status: BudgetStatus::Unbudgeted,
        };
    };
    let remaining_minor = Some(budget.saturating_sub(spent_minor));
    let used_percent = Some(if spent_minor <= 0 {
        0
    } else {
        ((i128::from(spent_minor) * 100) / i128::from(budget)).min(i128::from(i64::MAX)) as i64
    });
    let status = if spent_minor > budget {
        BudgetStatus::Over
    } else if i128::from(spent_minor) * 100 >= i128::from(budget) * 80 {
        BudgetStatus::Warning
    } else {
        BudgetStatus::Ok
    };
    BudgetEvaluation {
        remaining_minor,
        used_percent,
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::MAX_AMOUNT_MINOR;
    use time::macros::date;

    #[test]
    fn parse_month_valid_and_invalid() {
        assert_eq!(parse_month("2026-01"), Some(date!(2026 - 01 - 01)));
        assert_eq!(parse_month("2026-12"), Some(date!(2026 - 12 - 01)));
        assert_eq!(format_month(date!(2026 - 03 - 15)), "2026-03");
        assert_eq!(
            month_bounds(date!(2028 - 02 - 01)),
            (date!(2028 - 02 - 01), date!(2028 - 02 - 29))
        );
        assert_eq!(
            month_bounds(date!(2026 - 02 - 01)),
            (date!(2026 - 02 - 01), date!(2026 - 02 - 28))
        );

        for bad in [
            "",
            "2026-1",
            "2026-00",
            "2026-13",
            "2026-03-01",
            "1899-12",
            "2101-01",
            "2026/03",
            "２０２６-０３",
            "abcd-ef",
        ] {
            assert_eq!(parse_month(bad), None, "{bad}");
        }
    }

    #[test]
    fn evaluate_budget_thresholds() {
        assert_eq!(
            evaluate_budget(Some(100_000), 0),
            BudgetEvaluation {
                remaining_minor: Some(100_000),
                used_percent: Some(0),
                status: BudgetStatus::Ok,
            }
        );
        assert_eq!(
            evaluate_budget(Some(100_000), 79_999),
            BudgetEvaluation {
                remaining_minor: Some(20_001),
                used_percent: Some(79),
                status: BudgetStatus::Ok,
            }
        );
        assert_eq!(
            evaluate_budget(Some(100_000), 80_000),
            BudgetEvaluation {
                remaining_minor: Some(20_000),
                used_percent: Some(80),
                status: BudgetStatus::Warning,
            }
        );
        assert_eq!(
            evaluate_budget(Some(100_000), 99_999),
            BudgetEvaluation {
                remaining_minor: Some(1),
                used_percent: Some(99),
                status: BudgetStatus::Warning,
            }
        );
        assert_eq!(
            evaluate_budget(Some(500_000), 500_000),
            BudgetEvaluation {
                remaining_minor: Some(0),
                used_percent: Some(100),
                status: BudgetStatus::Warning,
            }
        );
        assert_eq!(
            evaluate_budget(Some(500_000), 500_001),
            BudgetEvaluation {
                remaining_minor: Some(-1),
                used_percent: Some(100),
                status: BudgetStatus::Over,
            }
        );
        assert_eq!(
            evaluate_budget(Some(100_000), -20_000),
            BudgetEvaluation {
                remaining_minor: Some(120_000),
                used_percent: Some(0),
                status: BudgetStatus::Ok,
            }
        );
        for unbudgeted in [None, Some(0), Some(-500)] {
            assert_eq!(
                evaluate_budget(unbudgeted, 50_000),
                BudgetEvaluation {
                    remaining_minor: None,
                    used_percent: None,
                    status: BudgetStatus::Unbudgeted,
                }
            );
        }
        assert_eq!(
            evaluate_budget(Some(MAX_AMOUNT_MINOR), MAX_AMOUNT_MINOR),
            BudgetEvaluation {
                remaining_minor: Some(0),
                used_percent: Some(100),
                status: BudgetStatus::Warning,
            }
        );
    }
}
