//! Pure recurring bill rules (decision 0009): date bounds, cycle advancement without
//! end-of-month drift, and due-state classification. No I/O, clock or randomness.

use serde::{Deserialize, Serialize};
use time::{Date, Duration, Month};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BillFrequency {
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl BillFrequency {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Quarterly => "quarterly",
            Self::Yearly => "yearly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            "quarterly" => Some(Self::Quarterly),
            "yearly" => Some(Self::Yearly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BillDueState {
    Overdue,
    DueToday,
    DueSoon,
    Upcoming,
    Paused,
}

/// Recurring bill `next_due_on` may be in the future; bounded to `1900-01-01..=2100-12-31`.
pub fn validate_bill_date(date: Date) -> bool {
    let min = Date::from_calendar_date(1900, Month::January, 1).expect("valid date");
    let max = Date::from_calendar_date(2100, Month::December, 31).expect("valid date");
    (min..=max).contains(&date)
}

fn add_months(date: Date, months: i32, due_day: i16) -> Date {
    let total = date.year() * 12 + i32::from(u8::from(date.month()) - 1) + months;
    let year = total.div_euclid(12);
    let month_idx = total.rem_euclid(12) as u8 + 1;
    let month = Month::try_from(month_idx).expect("valid month 1..=12");
    let day = (due_day.clamp(1, 31) as u8).min(month.length(year));
    Date::from_calendar_date(year, month, day).expect("clamped valid date")
}

/// Advances `current` by one billing cycle using `due_day` as the calendar anchor so
/// month-end dates never drift (e.g. Jan 31 -> Feb 28 -> Mar 31, leap Feb 29 -> Feb 28 -> Feb 29).
pub fn advance_due_date(current: Date, frequency: BillFrequency, due_day: i16) -> Date {
    match frequency {
        BillFrequency::Weekly => current + Duration::days(7),
        BillFrequency::Monthly => add_months(current, 1, due_day),
        BillFrequency::Quarterly => add_months(current, 3, due_day),
        BillFrequency::Yearly => add_months(current, 12, due_day),
    }
}

/// Returns `(days_until_due, due_state)` relative to `today` in the user's timezone.
pub fn classify_due(
    active: bool,
    next_due_on: Date,
    remind_days_before: i16,
    today: Date,
) -> (i32, BillDueState) {
    let days_until_due = (next_due_on - today)
        .whole_days()
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let state = if !active {
        BillDueState::Paused
    } else if days_until_due < 0 {
        BillDueState::Overdue
    } else if days_until_due == 0 {
        BillDueState::DueToday
    } else if days_until_due <= i32::from(remind_days_before) {
        BillDueState::DueSoon
    } else {
        BillDueState::Upcoming
    };
    (days_until_due, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn advance_due_date_preserves_end_of_month_anchor() {
        let mut d = date!(2026 - 01 - 31);
        d = advance_due_date(d, BillFrequency::Monthly, 31);
        assert_eq!(d, date!(2026 - 02 - 28));
        d = advance_due_date(d, BillFrequency::Monthly, 31);
        assert_eq!(d, date!(2026 - 03 - 31));
        d = advance_due_date(d, BillFrequency::Monthly, 31);
        assert_eq!(d, date!(2026 - 04 - 30));
        d = advance_due_date(d, BillFrequency::Monthly, 31);
        assert_eq!(d, date!(2026 - 05 - 31));

        let mut leap = date!(2028 - 02 - 29);
        leap = advance_due_date(leap, BillFrequency::Yearly, 29);
        assert_eq!(leap, date!(2029 - 02 - 28));
        leap = advance_due_date(leap, BillFrequency::Yearly, 29);
        assert_eq!(leap, date!(2030 - 02 - 28));
        leap = advance_due_date(leap, BillFrequency::Yearly, 29);
        assert_eq!(leap, date!(2031 - 02 - 28));
        leap = advance_due_date(leap, BillFrequency::Yearly, 29);
        assert_eq!(leap, date!(2032 - 02 - 29));
    }

    #[test]
    fn weekly_and_quarterly_advance() {
        assert_eq!(
            advance_due_date(date!(2026 - 12 - 28), BillFrequency::Weekly, 28),
            date!(2027 - 01 - 04)
        );
        let q1 = advance_due_date(date!(2026 - 11 - 30), BillFrequency::Quarterly, 30);
        assert_eq!(q1, date!(2027 - 02 - 28));
        let q2 = advance_due_date(q1, BillFrequency::Quarterly, 30);
        assert_eq!(q2, date!(2027 - 05 - 30));
    }

    #[test]
    fn classify_due_states() {
        let today = date!(2026 - 03 - 10);
        assert_eq!(
            classify_due(false, date!(2026 - 03 - 01), 3, today),
            (-9, BillDueState::Paused)
        );
        assert_eq!(
            classify_due(true, date!(2026 - 03 - 09), 3, today),
            (-1, BillDueState::Overdue)
        );
        assert_eq!(
            classify_due(true, date!(2026 - 03 - 10), 3, today),
            (0, BillDueState::DueToday)
        );
        assert_eq!(
            classify_due(true, date!(2026 - 03 - 11), 3, today),
            (1, BillDueState::DueSoon)
        );
        assert_eq!(
            classify_due(true, date!(2026 - 03 - 13), 3, today),
            (3, BillDueState::DueSoon)
        );
        assert_eq!(
            classify_due(true, date!(2026 - 03 - 14), 3, today),
            (4, BillDueState::Upcoming)
        );
        assert_eq!(
            classify_due(true, date!(2026 - 03 - 10), 0, today),
            (0, BillDueState::DueToday)
        );
        assert_eq!(
            classify_due(true, date!(2026 - 03 - 11), 0, today),
            (1, BillDueState::Upcoming)
        );
    }
}
