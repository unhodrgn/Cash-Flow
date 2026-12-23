//! The definitions of `tests/scenarios/TEMPLATE.yaml`, computed directly from posting rows. This is
//! the reference for the reports, so it shares no logic with `src/`.

use std::collections::BTreeMap;

use cashflow_api::domain::Kind;
use time::Date;

use super::format::{Amount, Expect, Period, Scenario};

/// One posting with what the figures need to know about its account.
pub struct Row {
    pub entry: usize,
    pub event_type: String,
    pub date: Date,
    /// The scenario alias: "bank", or the person for Receivable and Payable.
    pub account: String,
    pub kind: Kind,
    pub is_cash: bool,
    pub category_key: Option<String>,
    pub currency: String,
    pub amount_minor: i64,
}

/// A parent's total is its own postings plus its children's.
pub const LIVING: [&str; 5] = ["food", "coffee", "household", "entertainment", "clothing"];

/// The cash figures of one period and currency.
pub struct Cash {
    pub opening: i64,
    pub added: i64,
    pub inflow: i64,
    pub outflow: i64,
    pub closing: i64,
}

fn total<'a>(rows: impl Iterator<Item = &'a Row>) -> i64 {
    rows.map(|r| r.amount_minor).sum()
}

pub fn cash(rows: &[Row], from: Date, to: Date, currency: &str) -> Cash {
    let cash = || rows.iter().filter(|r| r.is_cash && r.currency == currency);
    let opens = |r: &Row| r.event_type == "opening_balance";
    let mut entries = BTreeMap::<usize, i64>::new();
    for r in cash().filter(|r| !opens(r) && r.date >= from && r.date <= to) {
        *entries.entry(r.entry).or_default() += r.amount_minor;
    }
    Cash {
        opening: total(cash().filter(|r| r.date < from || (opens(r) && r.date == from))),
        added: total(cash().filter(|r| opens(r) && r.date > from && r.date <= to)),
        inflow: entries.values().filter(|&&net| net > 0).sum(),
        outflow: -entries.values().filter(|&&net| net < 0).sum::<i64>(),
        closing: total(cash().filter(|r| r.date <= to)),
    }
}

/// The rows of the cash-flow table, all above 0: `income.<source>`, `expense.<top-level category>` or the
/// row's name. By event type, on purpose unlike the view `cash_flow_lines`, which goes by account.
pub fn cash_rows(rows: &[Row], from: Date, to: Date, currency: &str) -> BTreeMap<String, i64> {
    let mut entries = BTreeMap::<usize, Vec<&Row>>::new();
    for r in rows.iter().filter(|r| {
        r.currency == currency
            && r.date >= from
            && r.date <= to
            && r.event_type != "opening_balance"
    }) {
        entries.entry(r.entry).or_default().push(r);
    }
    let mut table = BTreeMap::<String, i64>::new();
    let mut add = |row: &str, amount: i64| {
        if amount != 0 {
            *table.entry(row.into()).or_default() += amount;
        }
    };
    for lines in entries.values() {
        let net = total(lines.iter().copied().filter(|r| r.is_cash));
        if net == 0 {
            continue;
        }
        let of = |kind: Kind| lines.iter().find(|r| r.kind == kind);
        let event = lines[0].event_type.as_str();
        // What the user or a fee spent; the rest of the money went to the event's own row.
        let mut spent = 0;
        if let Some(expense) = of(Kind::Expense).filter(|_| net < 0) {
            let key = expense.category_key.as_deref().unwrap();
            let top = if LIVING.contains(&key) { "living" } else { key };
            spent = expense.amount_minor;
            add(&format!("expense.{top}"), spent);
        }
        let rest = net.abs() - spent;
        match event {
            "income" => {
                let source = of(Kind::Income).unwrap().category_key.as_deref();
                add(&format!("income.{}", source.unwrap()), rest);
            }
            "refund" => {
                let theirs = -total(lines.iter().copied().filter(|r| r.kind == Kind::Receivable));
                add("collected", theirs);
                add("refund", rest - theirs);
            }
            "expense" => assert_eq!(rest, 0),
            "shared_expense" | "pay_for" | "lend" => add("lent", rest),
            "collect" => add("collected", rest),
            "borrow" => add("borrowed", rest),
            "repay" => add("repaid", rest),
            "card_payment" | "deposit_paid" | "deposit_returned" => add(event, rest),
            "transfer" | "exchange" | "adjustment" => {
                add(
                    &format!("{event}_{}", if net > 0 { "in" } else { "out" }),
                    rest,
                );
            }
            _ => panic!("{event} moves cash"),
        }
    }
    table
}

/// What each category was posted directly, a parent without its children; without zeros.
pub fn consumption(rows: &[Row], from: Date, to: Date, currency: &str) -> BTreeMap<String, i64> {
    let mut table = BTreeMap::new();
    for r in rows.iter().filter(|r| {
        r.kind == Kind::Expense && r.currency == currency && r.date >= from && r.date <= to
    }) {
        *table.entry(r.category_key.clone().unwrap()).or_default() += r.amount_minor;
    }
    table.retain(|_, amount| *amount != 0);
    table
}

/// The lines of the balance sheet at the end of `to` as (group, name) and the shown amount; without
/// zeros. A person has one line, their net (decision 0003, Q11); others keep their group (Q24).
pub fn balance_lines(rows: &[Row], to: Date, currency: &str) -> BTreeMap<(String, String), i64> {
    let mut sums = BTreeMap::<(&str, &str), i64>::new();
    for r in rows
        .iter()
        .filter(|r| r.date <= to && r.currency == currency)
    {
        let group = match r.kind {
            Kind::Receivable | Kind::Payable => "person",
            Kind::CreditCard => "cards",
            Kind::Loan => "loans",
            Kind::Deposit => "deposits",
            Kind::Income | Kind::Expense | Kind::Equity => continue,
            _ if r.is_cash => "cash",
            _ => "other_assets",
        };
        *sums.entry((group, &r.account)).or_default() += r.amount_minor;
    }
    let lines = sums.into_iter().filter(|(_, sum)| *sum != 0);
    lines
        .map(|((group, name), sum)| {
            let (group, shown) = match group {
                "person" if sum > 0 => ("receivables", sum),
                "person" => ("payables", -sum),
                "cards" | "loans" => (group, -sum),
                _ => (group, sum),
            };
            ((group.into(), name.into()), shown)
        })
        .collect()
}

/// Assets, receivables and debts at the end of `to`.
pub fn net_worth(rows: &[Row], to: Date, currency: &str) -> i64 {
    total(rows.iter().filter(|r| {
        r.date <= to
            && r.currency == currency
            && matches!(
                r.kind,
                Kind::Bank
                    | Kind::Cash
                    | Kind::Wallet
                    | Kind::Deposit
                    | Kind::OtherAsset
                    | Kind::Receivable
                    | Kind::CreditCard
                    | Kind::Loan
                    | Kind::Payable
            )
    }))
}

/// One line per expected figure that the rows do not give; empty means the scenario passes.
pub fn check(scenario: &Scenario, rows: &[Row]) -> Vec<String> {
    let mut failures = Vec::new();
    for block in &scenario.expect {
        // No `..`: a new field must be checked here.
        let Expect {
            period: Period { from, to },
            currency,
            balances,
            receivables,
            payables,
            opening_cash,
            accounts_added,
            cash_inflow,
            cash_outflow,
            net_cash_flow,
            closing_cash,
            cash_rows,
            income_total,
            consumption_total,
            consumption_by_category,
            net_worth,
            must_not: _,
        } = block;
        let (from, to) = (*from, *to);
        let mut compare = |field: &str, expected: &Amount, currency: &str, actual: i64| {
            let expected = expected.minor(currency);
            if expected != actual {
                failures.push(format!(
                    "{}: {from}..{to} {currency} {field}: expected {expected}, actual {actual}",
                    scenario.file
                ));
            }
        };

        let until = || rows.iter().filter(move |r| r.date <= to);
        let in_currency = || until().filter(|r| r.currency == *currency);
        let in_period = || in_currency().filter(|r| r.date >= from);

        for (alias, expected) in balances {
            let account = scenario
                .accounts
                .iter()
                .find(|a| a.alias == *alias)
                .unwrap_or_else(|| panic!("{}: no account {alias}", scenario.file));
            let own = || {
                until().filter(|r| {
                    r.account == *alias
                        && r.currency == account.currency
                        && matches!(
                            r.kind,
                            Kind::Bank
                                | Kind::Cash
                                | Kind::Wallet
                                | Kind::Deposit
                                | Kind::OtherAsset
                                | Kind::CreditCard
                                | Kind::Loan
                        )
                })
            };
            // A card or loan shows the amount owed.
            let owed = own().any(|r| matches!(r.kind, Kind::CreditCard | Kind::Loan));
            let actual = if owed { -total(own()) } else { total(own()) };
            compare(
                &format!("balances.{alias}"),
                expected,
                &account.currency,
                actual,
            );
        }
        for (field, people, kind, sign) in [
            ("receivables", receivables, Kind::Receivable, 1),
            ("payables", payables, Kind::Payable, -1),
        ] {
            for (person, expected) in people {
                let actual =
                    sign * total(in_currency().filter(|r| r.kind == kind && r.account == *person));
                compare(&format!("{field}.{person}"), expected, currency, actual);
            }
        }

        let cash = cash(rows, from, to, currency);
        let income = -total(in_period().filter(|r| r.kind == Kind::Income));
        let consumption = total(in_period().filter(|r| r.kind == Kind::Expense));
        for (field, expected, actual) in [
            ("opening_cash", opening_cash, cash.opening),
            ("accounts_added", accounts_added, cash.added),
            ("cash_inflow", cash_inflow, cash.inflow),
            ("cash_outflow", cash_outflow, cash.outflow),
            ("net_cash_flow", net_cash_flow, cash.inflow - cash.outflow),
            ("closing_cash", closing_cash, cash.closing),
            ("income_total", income_total, income),
            ("consumption_total", consumption_total, consumption),
            ("net_worth", net_worth, self::net_worth(rows, to, currency)),
        ] {
            if let Some(expected) = expected {
                compare(field, expected, currency, actual);
            }
        }
        if let Some(expected) = cash_rows {
            let actual = self::cash_rows(rows, from, to, currency);
            let none = Amount::zero();
            for row in expected
                .keys()
                .chain(actual.keys().filter(|k| !expected.contains_key(*k)))
            {
                compare(
                    &format!("cash_rows.{row}"),
                    expected.get(row).unwrap_or(&none),
                    currency,
                    actual.get(row).copied().unwrap_or(0),
                );
            }
        }
        for (category, expected) in consumption_by_category {
            let actual = total(in_period().filter(|r| {
                r.kind == Kind::Expense
                    && r.category_key.as_deref().is_some_and(|key| {
                        key == category || (category == "living" && LIVING.contains(&key))
                    })
            }));
            compare(
                &format!("consumption_by_category.{category}"),
                expected,
                currency,
                actual,
            );
        }
    }
    failures
}
