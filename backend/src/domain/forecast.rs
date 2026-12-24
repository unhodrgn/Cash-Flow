//! Pure forecast projection engine (decision 0013): O(1) cycle advancement without end-of-month
//! drift, end-of-day cash netting, shortfall detection starting on `today`, i128 overflow guards,
//! and exact day-by-day multi-currency conversion. No I/O, clock or randomness.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use time::{Date, Duration, Month};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    MAX_AMOUNT_MINOR, Money,
    bills::{BillFrequency, advance_due_date},
    fx::convert,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlannedDirection {
    Inflow,
    Outflow,
}

impl PlannedDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inflow => "inflow",
            Self::Outflow => "outflow",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "inflow" => Some(Self::Inflow),
            "outflow" => Some(Self::Outflow),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlannedFrequency {
    Once,
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl PlannedFrequency {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Quarterly => "quarterly",
            Self::Yearly => "yearly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "once" => Some(Self::Once),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            "quarterly" => Some(Self::Quarterly),
            "yearly" => Some(Self::Yearly),
            _ => None,
        }
    }

    pub fn as_bill_frequency(self) -> Option<BillFrequency> {
        match self {
            Self::Once => None,
            Self::Weekly => Some(BillFrequency::Weekly),
            Self::Monthly => Some(BillFrequency::Monthly),
            Self::Quarterly => Some(BillFrequency::Quarterly),
            Self::Yearly => Some(BillFrequency::Yearly),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ForecastSource {
    Bill,
    PlannedItem,
}

#[derive(Debug, Clone)]
pub struct OpeningCash {
    pub currency: String,
    pub amount_minor: i64,
}

#[derive(Debug, Clone)]
pub struct ForecastBillInput {
    pub id: Uuid,
    pub name: String,
    pub currency: String,
    pub amount_minor: i64,
    pub frequency: BillFrequency,
    pub due_day: i16,
    pub next_due_on: Date,
    pub affects_cash: bool,
    pub account_name: Option<String>,
    pub category_key: String,
}

#[derive(Debug, Clone)]
pub struct ForecastPlannedInput {
    pub id: Uuid,
    pub name: String,
    pub direction: PlannedDirection,
    pub currency: String,
    pub amount_minor: i64,
    pub frequency: PlannedFrequency,
    pub due_day: i16,
    pub next_on: Date,
    pub ends_on: Option<Date>,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ForecastInput {
    pub today: Date,
    pub days: u16,
    pub base_currency: String,
    pub opening_cash: Vec<OpeningCash>,
    pub bills: Vec<ForecastBillInput>,
    pub planned_items: Vec<ForecastPlannedInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ForecastEvent {
    pub date: Date,
    pub source: ForecastSource,
    pub source_id: Uuid,
    pub name: String,
    pub direction: PlannedDirection,
    pub amount: Money,
    pub affects_cash: bool,
    pub overdue: bool,
    pub original_due_on: Option<Date>,
    pub account_name: Option<String>,
    pub category_key: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ForecastDay {
    pub date: Date,
    pub inflow: Money,
    pub outflow: Money,
    pub net: Money,
    pub closing_cash: Money,
    pub events: Vec<ForecastEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct CurrencyForecast {
    pub currency: String,
    pub opening_cash: Money,
    pub total_inflow: Money,
    pub total_outflow: Money,
    pub closing_cash: Money,
    pub lowest_cash: Money,
    pub lowest_on: Date,
    pub first_shortfall_on: Option<Date>,
    pub days: Vec<ForecastDay>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedForecastTotals {
    pub opening_cash: Money,
    pub total_inflow: Money,
    pub total_outflow: Money,
    pub closing_cash: Money,
    pub lowest_cash: Money,
    pub lowest_on: Date,
    pub first_shortfall_on: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForecastProjection {
    pub from: Date,
    pub to: Date,
    pub days: u16,
    pub currencies: Vec<CurrencyForecast>,
    pub overflowed: bool,
}

fn clamp_minor(v: i128, overflowed: &mut bool) -> i64 {
    if v.unsigned_abs() > MAX_AMOUNT_MINOR.unsigned_abs() as u128 {
        *overflowed = true;
    }
    v.clamp(-i128::from(MAX_AMOUNT_MINOR), i128::from(MAX_AMOUNT_MINOR)) as i64
}

fn money(amount_minor: i64, currency: &str) -> Money {
    Money {
        amount_minor,
        currency: currency.into(),
    }
}

fn add_months_anchored(start: Date, months: i32, due_day: i16) -> Date {
    let total = start.year() * 12 + i32::from(u8::from(start.month()) - 1) + months;
    let year = total.div_euclid(12);
    let month_idx = total.rem_euclid(12) as u8 + 1;
    let month = Month::try_from(month_idx).expect("valid month 1..=12");
    let day = (due_day.clamp(1, 31) as u8).min(month.length(year));
    Date::from_calendar_date(year, month, day).expect("clamped valid date")
}

/// Jumps in O(1) from `start` to the first scheduled occurrence on or after `target`,
/// preserving `due_day` end-of-month anchoring.
pub fn first_on_or_after(
    start: Date,
    frequency: BillFrequency,
    due_day: i16,
    target: Date,
) -> Date {
    if start >= target {
        return start;
    }
    match frequency {
        BillFrequency::Weekly => {
            let days_diff = (target - start).whole_days();
            let weeks = (days_diff + 6) / 7;
            start + Duration::days(weeks * 7)
        }
        BillFrequency::Monthly | BillFrequency::Quarterly | BillFrequency::Yearly => {
            let step = match frequency {
                BillFrequency::Monthly => 1,
                BillFrequency::Quarterly => 3,
                BillFrequency::Yearly => 12,
                BillFrequency::Weekly => unreachable!(),
            };
            let start_ym = start.year() * 12 + i32::from(u8::from(start.month()) - 1);
            let target_ym = target.year() * 12 + i32::from(u8::from(target.month()) - 1);
            let diff_months = (target_ym - start_ym).max(0);
            // `.max(1)` prevents snapping `start` to `due_day` within its own month.
            let cycles = (diff_months / step).max(1);
            let mut d = add_months_anchored(start, cycles * step, due_day);
            while d < target {
                d = advance_due_date(d, frequency, due_day);
            }
            d
        }
    }
}

/// Jumps in O(1) from `start` to the first scheduled occurrence strictly after `target`.
pub fn first_after(
    start: Date,
    frequency: BillFrequency,
    due_day: i16,
    target: Date,
) -> Option<Date> {
    let next_day = target.next_day()?;
    Some(first_on_or_after(start, frequency, due_day, next_day))
}

/// Projects active recurring bills and planned cash items across `today..=today+(days-1)`.
pub fn build_forecast(input: ForecastInput) -> ForecastProjection {
    let days = input.days.clamp(1, 365);
    let from = input.today;
    let to = from + Duration::days(i64::from(days) - 1);

    let mut opening_map: HashMap<String, i64> = HashMap::new();
    let mut currency_set: BTreeSet<String> = BTreeSet::new();
    for oc in input.opening_cash {
        *opening_map.entry(oc.currency.clone()).or_insert(0) += oc.amount_minor;
        currency_set.insert(oc.currency);
    }

    let mut events_by_currency: HashMap<String, BTreeMap<Date, Vec<ForecastEvent>>> =
        HashMap::new();
    let mut push_event = |currency: &str, event: ForecastEvent| {
        currency_set.insert(currency.to_string());
        events_by_currency
            .entry(currency.to_string())
            .or_default()
            .entry(event.date)
            .or_default()
            .push(event);
    };

    for bill in input.bills {
        let mut next = if bill.next_due_on < from {
            push_event(
                &bill.currency,
                ForecastEvent {
                    date: from,
                    source: ForecastSource::Bill,
                    source_id: bill.id,
                    name: bill.name.clone(),
                    direction: PlannedDirection::Outflow,
                    amount: money(bill.amount_minor, &bill.currency),
                    affects_cash: bill.affects_cash,
                    overdue: true,
                    original_due_on: Some(bill.next_due_on),
                    account_name: bill.account_name.clone(),
                    category_key: Some(bill.category_key.clone()),
                    note: None,
                },
            );
            first_after(bill.next_due_on, bill.frequency, bill.due_day, from)
        } else {
            Some(bill.next_due_on)
        };

        while let Some(d) = next {
            if d > to {
                break;
            }
            push_event(
                &bill.currency,
                ForecastEvent {
                    date: d,
                    source: ForecastSource::Bill,
                    source_id: bill.id,
                    name: bill.name.clone(),
                    direction: PlannedDirection::Outflow,
                    amount: money(bill.amount_minor, &bill.currency),
                    affects_cash: bill.affects_cash,
                    overdue: false,
                    original_due_on: None,
                    account_name: bill.account_name.clone(),
                    category_key: Some(bill.category_key.clone()),
                    note: None,
                },
            );
            let advanced = advance_due_date(d, bill.frequency, bill.due_day);
            if advanced <= d {
                break;
            }
            next = Some(advanced);
        }
    }

    for item in input.planned_items {
        match item.frequency.as_bill_frequency() {
            None => {
                if (from..=to).contains(&item.next_on) {
                    push_event(
                        &item.currency,
                        ForecastEvent {
                            date: item.next_on,
                            source: ForecastSource::PlannedItem,
                            source_id: item.id,
                            name: item.name,
                            direction: item.direction,
                            amount: money(item.amount_minor, &item.currency),
                            affects_cash: true,
                            overdue: false,
                            original_due_on: None,
                            account_name: None,
                            category_key: None,
                            note: item.note,
                        },
                    );
                }
            }
            Some(bf) => {
                let limit = item.ends_on.map_or(to, |e| e.min(to));
                if limit < from {
                    continue;
                }
                let mut d = first_on_or_after(item.next_on, bf, item.due_day, from);
                while d <= limit {
                    push_event(
                        &item.currency,
                        ForecastEvent {
                            date: d,
                            source: ForecastSource::PlannedItem,
                            source_id: item.id,
                            name: item.name.clone(),
                            direction: item.direction,
                            amount: money(item.amount_minor, &item.currency),
                            affects_cash: true,
                            overdue: false,
                            original_due_on: None,
                            account_name: None,
                            category_key: None,
                            note: item.note.clone(),
                        },
                    );
                    let advanced = advance_due_date(d, bf, item.due_day);
                    if advanced <= d {
                        break;
                    }
                    d = advanced;
                }
            }
        }
    }

    let mut ordered_currencies: Vec<String> = currency_set.into_iter().collect();
    ordered_currencies.sort_by(|a, b| {
        let a_not_base = *a != input.base_currency;
        let b_not_base = *b != input.base_currency;
        a_not_base.cmp(&b_not_base).then_with(|| a.cmp(b))
    });

    let mut overflowed = false;
    let currencies = ordered_currencies
        .into_iter()
        .map(|currency| {
            let opening = i128::from(opening_map.get(&currency).copied().unwrap_or(0));
            let days_map = events_by_currency.remove(&currency).unwrap_or_default();
            let has_today_events = days_map.contains_key(&from);

            let mut running = opening;
            let mut total_inflow: i128 = 0;
            let mut total_outflow: i128 = 0;
            let mut lowest_cash = opening;
            let mut lowest_on = from;
            let mut first_shortfall_on = (!has_today_events && opening < 0).then_some(from);
            let mut evaluated = !has_today_events;
            let mut forecast_days = Vec::with_capacity(days_map.len());

            for (date, mut events) in days_map {
                events.sort_by(|a, b| {
                    b.overdue
                        .cmp(&a.overdue)
                        .then_with(|| a.direction.cmp(&b.direction))
                        .then_with(|| a.name.cmp(&b.name))
                        .then_with(|| a.source_id.cmp(&b.source_id))
                });
                let mut day_in: i128 = 0;
                let mut day_out: i128 = 0;
                for ev in &events {
                    if !ev.affects_cash {
                        continue;
                    }
                    match ev.direction {
                        PlannedDirection::Inflow => day_in += i128::from(ev.amount.amount_minor),
                        PlannedDirection::Outflow => day_out += i128::from(ev.amount.amount_minor),
                    }
                }
                let day_net = day_in - day_out;
                running += day_net;
                total_inflow += day_in;
                total_outflow += day_out;

                if !evaluated || running < lowest_cash {
                    lowest_cash = running;
                    lowest_on = date;
                    evaluated = true;
                }
                if first_shortfall_on.is_none() && running < 0 {
                    first_shortfall_on = Some(date);
                }

                forecast_days.push(ForecastDay {
                    date,
                    inflow: money(clamp_minor(day_in, &mut overflowed), &currency),
                    outflow: money(clamp_minor(day_out, &mut overflowed), &currency),
                    net: money(clamp_minor(day_net, &mut overflowed), &currency),
                    closing_cash: money(clamp_minor(running, &mut overflowed), &currency),
                    events,
                });
            }

            CurrencyForecast {
                opening_cash: money(clamp_minor(opening, &mut overflowed), &currency),
                total_inflow: money(clamp_minor(total_inflow, &mut overflowed), &currency),
                total_outflow: money(clamp_minor(total_outflow, &mut overflowed), &currency),
                closing_cash: money(clamp_minor(running, &mut overflowed), &currency),
                lowest_cash: money(clamp_minor(lowest_cash, &mut overflowed), &currency),
                lowest_on,
                first_shortfall_on,
                days: forecast_days,
                currency,
            }
        })
        .collect();

    ForecastProjection {
        from,
        to,
        days,
        currencies,
        overflowed,
    }
}

/// Computes converted multi-currency totals by walking `from` plus the sorted union of event
/// dates day-by-day. Returns `None` if all currencies match `base`, a rate is missing, or any
/// sum overflows `MAX_AMOUNT_MINOR` / `i64`.
pub fn compute_converted_totals(
    proj: &ForecastProjection,
    base: &str,
    rates: &[(String, Decimal)],
) -> Option<ConvertedForecastTotals> {
    let from = proj.from;
    let currencies = &proj.currencies;
    if proj.overflowed || currencies.is_empty() || currencies.iter().all(|c| c.currency == base) {
        return None;
    }

    let rate_for = |currency: &str| -> Option<Decimal> {
        rates.iter().find(|(c, _)| c == currency).map(|(_, r)| *r)
    };

    let convert_vec = |items: &[Money]| -> Option<i64> {
        let mut sum: i64 = 0;
        for m in items {
            let converted = if m.currency == base {
                m.amount_minor
            } else {
                convert(m, base, rate_for(&m.currency)?)?.amount_minor
            };
            sum = sum.checked_add(converted)?;
        }
        (sum.unsigned_abs() <= MAX_AMOUNT_MINOR.unsigned_abs()).then_some(sum)
    };

    let openings: Vec<Money> = currencies.iter().map(|c| c.opening_cash.clone()).collect();
    let inflows: Vec<Money> = currencies.iter().map(|c| c.total_inflow.clone()).collect();
    let outflows: Vec<Money> = currencies.iter().map(|c| c.total_outflow.clone()).collect();
    let closings: Vec<Money> = currencies.iter().map(|c| c.closing_cash.clone()).collect();

    let opening_cash = convert_vec(&openings)?;
    let total_inflow = convert_vec(&inflows)?;
    let total_outflow = convert_vec(&outflows)?;
    let closing_cash = convert_vec(&closings)?;

    let mut all_dates: BTreeSet<Date> = BTreeSet::new();
    all_dates.insert(from);
    for c in currencies {
        for d in &c.days {
            all_dates.insert(d.date);
        }
    }

    let mut balances: Vec<Money> = openings;
    let mut cursors: Vec<usize> = vec![0; currencies.len()];
    let mut lowest_cash: Option<i64> = None;
    let mut lowest_on = from;
    let mut first_shortfall_on: Option<Date> = None;

    for date in all_dates {
        for (i, c) in currencies.iter().enumerate() {
            if let Some(day) = c.days.get(cursors[i])
                && day.date == date
            {
                balances[i] = day.closing_cash.clone();
                cursors[i] += 1;
            }
        }
        let day_total = convert_vec(&balances)?;
        if lowest_cash.is_none_or(|low| day_total < low) {
            lowest_cash = Some(day_total);
            lowest_on = date;
        }
        if first_shortfall_on.is_none() && day_total < 0 {
            first_shortfall_on = Some(date);
        }
    }

    Some(ConvertedForecastTotals {
        opening_cash: money(opening_cash, base),
        total_inflow: money(total_inflow, base),
        total_outflow: money(total_outflow, base),
        closing_cash: money(closing_cash, base),
        lowest_cash: money(lowest_cash?, base),
        lowest_on,
        first_shortfall_on,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn bill(
        name: &str,
        currency: &str,
        amount_minor: i64,
        frequency: BillFrequency,
        due_day: i16,
        next_due_on: Date,
        affects_cash: bool,
    ) -> ForecastBillInput {
        ForecastBillInput {
            id: Uuid::new_v4(),
            name: name.into(),
            currency: currency.into(),
            amount_minor,
            frequency,
            due_day,
            next_due_on,
            affects_cash,
            account_name: None,
            category_key: "living".into(),
        }
    }

    fn planned(
        name: &str,
        direction: PlannedDirection,
        currency: &str,
        amount_minor: i64,
        frequency: PlannedFrequency,
        next_on: Date,
        ends_on: Option<Date>,
    ) -> ForecastPlannedInput {
        ForecastPlannedInput {
            id: Uuid::new_v4(),
            name: name.into(),
            direction,
            currency: currency.into(),
            amount_minor,
            frequency,
            due_day: i16::from(next_on.day()),
            next_on,
            ends_on,
            note: None,
        }
    }

    #[test]
    fn first_on_or_after_matches_bruteforce_and_jumps_1900_weekly() {
        let cases = [
            (
                date!(2026 - 01 - 31),
                BillFrequency::Monthly,
                31,
                date!(2026 - 05 - 15),
            ),
            (
                date!(2026 - 01 - 10),
                BillFrequency::Monthly,
                31,
                date!(2026 - 01 - 20),
            ),
            (
                date!(2028 - 02 - 29),
                BillFrequency::Yearly,
                29,
                date!(2032 - 02 - 29),
            ),
            (
                date!(2026 - 11 - 30),
                BillFrequency::Quarterly,
                30,
                date!(2027 - 06 - 01),
            ),
            (
                date!(2026 - 01 - 05),
                BillFrequency::Weekly,
                5,
                date!(2026 - 03 - 01),
            ),
        ];
        for (start, freq, due_day, target) in cases {
            let mut brute = start;
            while brute < target {
                brute = advance_due_date(brute, freq, due_day);
            }
            assert_eq!(first_on_or_after(start, freq, due_day, target), brute);
        }

        // Start in 1900 jumps in O(1) to exact weekly cadence on/after 2026-12-24.
        let jumped = first_on_or_after(
            date!(1900 - 01 - 01),
            BillFrequency::Weekly,
            1,
            date!(2026 - 12 - 24),
        );
        assert!(jumped >= date!(2026 - 12 - 24));
        assert!((jumped - date!(2026 - 12 - 24)).whole_days() < 7);
        assert_eq!((jumped - date!(1900 - 01 - 01)).whole_days() % 7, 0);
    }

    #[test]
    fn same_day_inflow_and_outflow_net_at_end_of_day() {
        let today = date!(2026 - 12 - 24);
        let proj = build_forecast(ForecastInput {
            today,
            days: 30,
            base_currency: "KRW".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: 100_000,
            }],
            bills: vec![bill(
                "Rent",
                "KRW",
                800_000,
                BillFrequency::Monthly,
                25,
                date!(2026 - 12 - 25),
                true,
            )],
            planned_items: vec![planned(
                "Salary",
                PlannedDirection::Inflow,
                "KRW",
                3_000_000,
                PlannedFrequency::Once,
                date!(2026 - 12 - 25),
                None,
            )],
        });
        let krw = &proj.currencies[0];
        assert_eq!(krw.first_shortfall_on, None);
        assert_eq!(krw.lowest_cash.amount_minor, 100_000);
        assert_eq!(krw.closing_cash.amount_minor, 2_300_000);
        assert_eq!(krw.days.len(), 1);
        assert_eq!(krw.days[0].net.amount_minor, 2_200_000);
    }

    #[test]
    fn negative_opening_cash_flags_today_unless_rescued_on_today() {
        let today = date!(2026 - 12 - 24);
        let proj_empty = build_forecast(ForecastInput {
            today,
            days: 30,
            base_currency: "KRW".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: -50_000,
            }],
            bills: vec![],
            planned_items: vec![],
        });
        assert_eq!(proj_empty.currencies[0].lowest_on, today);
        assert_eq!(proj_empty.currencies[0].lowest_cash.amount_minor, -50_000);
        assert_eq!(proj_empty.currencies[0].first_shortfall_on, Some(today));

        let proj_rescued = build_forecast(ForecastInput {
            today,
            days: 30,
            base_currency: "KRW".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: -50_000,
            }],
            bills: vec![],
            planned_items: vec![planned(
                "Transfer in",
                PlannedDirection::Inflow,
                "KRW",
                100_000,
                PlannedFrequency::Once,
                today,
                None,
            )],
        });
        assert_eq!(proj_rescued.currencies[0].first_shortfall_on, None);
        assert_eq!(proj_rescued.currencies[0].lowest_cash.amount_minor, 50_000);
    }

    #[test]
    fn overdue_bill_emits_once_on_today_then_advances_past_today() {
        let today = date!(2026 - 12 - 24);
        let proj = build_forecast(ForecastInput {
            today,
            days: 30,
            base_currency: "KRW".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: 500_000,
            }],
            bills: vec![bill(
                "Internet",
                "KRW",
                30_000,
                BillFrequency::Monthly,
                1,
                date!(2026 - 06 - 01),
                true,
            )],
            planned_items: vec![],
        });
        let krw = &proj.currencies[0];
        assert_eq!(krw.days.len(), 2);
        assert_eq!(krw.days[0].date, today);
        assert!(krw.days[0].events[0].overdue);
        assert_eq!(
            krw.days[0].events[0].original_due_on,
            Some(date!(2026 - 06 - 01))
        );
        assert_eq!(krw.days[1].date, date!(2027 - 01 - 01));
        assert!(!krw.days[1].events[0].overdue);
        assert_eq!(krw.closing_cash.amount_minor, 440_000);
    }

    #[test]
    fn once_past_skipped_and_recurring_ends_on_respected() {
        let today = date!(2026 - 12 - 24);
        let proj = build_forecast(ForecastInput {
            today,
            days: 30,
            base_currency: "USD".into(),
            opening_cash: vec![],
            bills: vec![],
            planned_items: vec![
                planned(
                    "Old bonus",
                    PlannedDirection::Inflow,
                    "USD",
                    10_000,
                    PlannedFrequency::Once,
                    date!(2026 - 12 - 01),
                    None,
                ),
                planned(
                    "Short stipend",
                    PlannedDirection::Inflow,
                    "USD",
                    5_000,
                    PlannedFrequency::Weekly,
                    date!(2026 - 12 - 17),
                    Some(date!(2027 - 01 - 01)),
                ),
            ],
        });
        let usd = &proj.currencies[0];
        assert_eq!(usd.days.len(), 2);
        assert_eq!(usd.days[0].date, date!(2026 - 12 - 24));
        assert_eq!(usd.days[1].date, date!(2026 - 12 - 31));
        assert_eq!(usd.total_inflow.amount_minor, 10_000);
    }

    #[test]
    fn non_cash_bill_shown_without_changing_running_cash() {
        let today = date!(2026 - 12 - 24);
        let proj = build_forecast(ForecastInput {
            today,
            days: 10,
            base_currency: "KRW".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: 200_000,
            }],
            bills: vec![bill(
                "Streaming (card)",
                "KRW",
                17_000,
                BillFrequency::Monthly,
                26,
                date!(2026 - 12 - 26),
                false,
            )],
            planned_items: vec![],
        });
        let krw = &proj.currencies[0];
        assert_eq!(krw.days.len(), 1);
        assert_eq!(krw.days[0].outflow.amount_minor, 0);
        assert_eq!(krw.closing_cash.amount_minor, 200_000);
        assert!(!krw.days[0].events[0].affects_cash);
    }

    #[test]
    fn event_only_currency_included_with_base_first() {
        let today = date!(2026 - 12 - 24);
        let proj = build_forecast(ForecastInput {
            today,
            days: 10,
            base_currency: "KRW".into(),
            opening_cash: vec![OpeningCash {
                currency: "USD".into(),
                amount_minor: 1_000,
            }],
            bills: vec![],
            planned_items: vec![planned(
                "KRW rent",
                PlannedDirection::Outflow,
                "KRW",
                500_000,
                PlannedFrequency::Once,
                date!(2026 - 12 - 25),
                None,
            )],
        });
        assert_eq!(proj.currencies[0].currency, "KRW");
        assert_eq!(proj.currencies[0].opening_cash.amount_minor, 0);
        assert_eq!(proj.currencies[0].closing_cash.amount_minor, -500_000);
        assert_eq!(proj.currencies[1].currency, "USD");
    }

    #[test]
    fn converted_totals_walk_day_by_day_not_sum_of_minimums() {
        let today = date!(2026 - 12 - 24);
        let proj = build_forecast(ForecastInput {
            today,
            days: 10,
            base_currency: "USD".into(),
            opening_cash: vec![
                OpeningCash {
                    currency: "USD".into(),
                    amount_minor: 100,
                },
                OpeningCash {
                    currency: "CNY".into(),
                    amount_minor: 100,
                },
            ],
            bills: vec![],
            planned_items: vec![
                // Day +1: USD drops to -50 (CNY still +100 -> converted = +50)
                planned(
                    "USD out",
                    PlannedDirection::Outflow,
                    "USD",
                    150,
                    PlannedFrequency::Once,
                    date!(2026 - 12 - 25),
                    None,
                ),
                // Day +2: USD recovers to +150
                planned(
                    "USD in",
                    PlannedDirection::Inflow,
                    "USD",
                    200,
                    PlannedFrequency::Once,
                    date!(2026 - 12 - 26),
                    None,
                ),
                // Day +3: CNY drops to -50 (USD is +150 -> converted = +100)
                planned(
                    "CNY out",
                    PlannedDirection::Outflow,
                    "CNY",
                    150,
                    PlannedFrequency::Once,
                    date!(2026 - 12 - 27),
                    None,
                ),
            ],
        });
        // Sum of separate minimums would be -50 + -50 = -100 (false shortfall).
        // True day-by-day lowest is +50 on 2026-12-25 (no shortfall!).
        let converted =
            compute_converted_totals(&proj, "USD", &[("CNY".into(), Decimal::ONE)]).unwrap();
        assert_eq!(converted.lowest_cash.amount_minor, 50);
        assert_eq!(converted.lowest_on, date!(2026 - 12 - 25));
        assert_eq!(converted.first_shortfall_on, None);
    }

    #[test]
    fn overflow_clamps_without_panic_and_converted_returns_none() {
        let today = date!(2026 - 01 - 01);
        let proj = build_forecast(ForecastInput {
            today,
            days: 365,
            base_currency: "KRW".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: MAX_AMOUNT_MINOR,
            }],
            bills: vec![],
            planned_items: vec![planned(
                "Huge weekly",
                PlannedDirection::Inflow,
                "KRW",
                MAX_AMOUNT_MINOR,
                PlannedFrequency::Weekly,
                today,
                None,
            )],
        });
        assert!(proj.overflowed);
        assert_eq!(
            proj.currencies[0].closing_cash.amount_minor,
            MAX_AMOUNT_MINOR
        );

        // Even when a clamped KRW overflow shrinks below MAX_AMOUNT_MINOR in USD, return None.
        let proj_clamped_fx = build_forecast(ForecastInput {
            today,
            days: 365,
            base_currency: "USD".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: MAX_AMOUNT_MINOR,
            }],
            bills: vec![],
            planned_items: vec![planned(
                "Huge weekly KRW",
                PlannedDirection::Inflow,
                "KRW",
                MAX_AMOUNT_MINOR,
                PlannedFrequency::Weekly,
                today,
                None,
            )],
        });
        assert!(proj_clamped_fx.overflowed);
        assert_eq!(
            compute_converted_totals(
                &proj_clamped_fx,
                "USD",
                &[("KRW".into(), Decimal::new(1, 3))],
            ),
            None
        );

        let proj_fx = build_forecast(ForecastInput {
            today,
            days: 10,
            base_currency: "USD".into(),
            opening_cash: vec![OpeningCash {
                currency: "KRW".into(),
                amount_minor: MAX_AMOUNT_MINOR,
            }],
            bills: vec![],
            planned_items: vec![planned(
                "USD bump",
                PlannedDirection::Inflow,
                "USD",
                10,
                PlannedFrequency::Once,
                date!(2026 - 01 - 02),
                None,
            )],
        });
        let overflowed =
            compute_converted_totals(&proj_fx, "USD", &[("KRW".into(), Decimal::from(1000))]);
        assert_eq!(overflowed, None);
    }
}
