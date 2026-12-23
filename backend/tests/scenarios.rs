mod common;
mod scenario_support;

use std::collections::HashSet;

use cashflow_api::domain::{Kind, categories};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use scenario_support::figures::{cash, cash_rows, check, net_worth};
use scenario_support::format::{Amount, Event, Scenario, load_all, scenario_files};
use scenario_support::{in_memory, postgres};
use sqlx::PgPool;
use time::{Date, Month};

/// (id, refund_of, account aliases, person aliases) named by an event.
fn refs<'a>(
    file: &str,
    event: &'a Event,
) -> (Option<&'a str>, Option<&'a str>, Vec<&'a str>, Vec<&'a str>) {
    use Event::*;
    let mut refund_of_id = None;
    let (id, accounts, people) = match event {
        Income { id, to, .. } => (id, vec![to], vec![]),
        Expense {
            id,
            from,
            paid_by,
            forgiven,
            ..
        } => {
            let named = [from, paid_by, forgiven].into_iter().flatten().count();
            assert_eq!(named, 1, "{file}: one of from, paid_by, forgiven");
            (
                id,
                from.iter().collect(),
                paid_by.iter().chain(forgiven).collect(),
            )
        }
        CardPayment { id, card, from, .. } => (id, vec![card, from], vec![]),
        CardFee { id, card, .. } => (id, vec![card], vec![]),
        Transfer { id, from, to, .. } => (id, vec![from, to], vec![]),
        Lend {
            id, from, person, ..
        } => (id, vec![from], vec![person]),
        Collect { id, to, person, .. } => (id, vec![to], vec![person]),
        Borrow {
            id,
            to,
            person,
            loan,
            ..
        } => {
            assert!(
                person.is_some() != loan.is_some(),
                "{file}: borrow needs person or loan"
            );
            (
                id,
                [Some(to), loan.as_ref()].into_iter().flatten().collect(),
                person.iter().collect(),
            )
        }
        Repay {
            id,
            from,
            person,
            loan,
            ..
        } => {
            assert!(
                person.is_some() != loan.is_some(),
                "{file}: repay needs person or loan"
            );
            (
                id,
                [Some(from), loan.as_ref()].into_iter().flatten().collect(),
                person.iter().collect(),
            )
        }
        SharedExpense {
            id, from, person, ..
        } => (id, vec![from], vec![person]),
        PayFor {
            id, from, person, ..
        } => (id, vec![from], vec![person]),
        Refund {
            id,
            to,
            refund_of,
            person,
            ..
        } => {
            refund_of_id = Some(refund_of.as_str());
            (id, vec![to], person.iter().collect())
        }
        DepositPaid {
            id, from, deposit, ..
        } => (id, vec![from, deposit], vec![]),
        DepositReturned {
            id, to, deposit, ..
        } => (id, vec![to, deposit], vec![]),
        Exchange { id, from, to, .. } => (id, vec![from, to], vec![]),
        Adjustment { id, account, .. } => (id, vec![account], vec![]),
    };
    (
        id.as_deref(),
        refund_of_id,
        accounts.into_iter().map(String::as_str).collect(),
        people.into_iter().map(String::as_str).collect(),
    )
}

#[test]
fn scenario_files_are_valid() {
    let scenarios = load_all();
    assert!(scenarios.len() >= 21, "only {} scenarios", scenarios.len());
    for s in scenarios {
        let accounts: HashSet<&str> = s.accounts.iter().map(|a| a.alias.as_str()).collect();
        let people: HashSet<&str> = s.people.iter().map(|p| p.alias.as_str()).collect();
        assert_eq!(accounts.len(), s.accounts.len(), "{}: same alias", s.file);
        assert_eq!(people.len(), s.people.len(), "{}: same person", s.file);
        let mut ids = HashSet::new();
        let check = |set: &HashSet<&str>, alias: &str| {
            assert!(set.contains(alias), "{}: undeclared alias {alias}", s.file);
        };
        for event in &s.events {
            let (id, refund_of, used_accounts, used_people) = refs(&s.file, event);
            used_accounts.iter().for_each(|a| check(&accounts, a));
            used_people.iter().for_each(|p| check(&people, p));
            if let Some(target) = refund_of {
                assert!(ids.contains(target), "{}: no earlier id {target}", s.file);
            }
            ids.extend(id);
        }
        for block in &s.expect {
            block.balances.keys().for_each(|a| check(&accounts, a));
            block.receivables.keys().for_each(|p| check(&people, p));
            block.payables.keys().for_each(|p| check(&people, p));
            for key in block.consumption_by_category.keys() {
                assert!(
                    categories::find(Kind::Expense, key).is_some(),
                    "{}: unknown category {key}",
                    s.file
                );
            }
        }
    }
}

#[test]
fn expected_cash_adds_up() {
    for s in load_all() {
        for block in &s.expect {
            let minor = |a: &Option<Amount>| a.as_ref().map(|a| a.minor(&block.currency));
            let at = format!("{}: period from {}", s.file, block.period.from);
            let net = minor(&block.net_cash_flow);
            let flow = minor(&block.cash_inflow)
                .zip(minor(&block.cash_outflow))
                .map(|(inflow, outflow)| inflow - outflow);
            if let (Some(closing), Some(opening), Some(change)) = (
                minor(&block.closing_cash),
                minor(&block.opening_cash),
                net.or(flow),
            ) {
                let added = minor(&block.accounts_added).unwrap_or(0);
                assert_eq!(closing, opening + added + change, "{at}");
            }
            if let (Some(net), Some(flow)) = (net, flow) {
                assert_eq!(net, flow, "{at}");
            }
        }
    }
}

#[test]
fn no_open_questions() {
    for (file, content) in scenario_files() {
        assert!(!content.contains("PROPOSED"), "{file} has an open question");
    }
}

#[test]
fn amounts_are_exact() {
    let minor = |yaml: &str, currency: &str| {
        serde_saphyr::from_str::<Amount>(yaml)
            .unwrap()
            .minor(currency)
    };
    assert_eq!(minor("\"12.50\"", "CNY"), 1250);
    assert_eq!(minor("9500", "KRW"), 9500);
    assert_eq!(minor("\"-0.05\"", "USD"), -5);
    assert!(serde_saphyr::from_str::<Amount>("12.50").is_err());
    for bad in ["", "-", ".", ".5", "5.", "+5", "abc"] {
        let parsed = serde_saphyr::from_str::<Amount>(&format!("\"{bad}\""));
        assert!(parsed.is_err(), "{bad:?} parsed");
    }
    for (yaml, currency) in [("\"1.234\"", "CNY"), ("\"1.5\"", "KRW")] {
        assert!(std::panic::catch_unwind(|| minor(yaml, currency)).is_err());
    }
}

#[test]
fn scenarios_pass_on_domain() {
    let failures: Vec<String> = load_all()
        .iter()
        .flat_map(|s| check(s, &in_memory::rows(s)))
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[sqlx::test]
async fn scenarios_pass_on_postgres(pool: PgPool) {
    let state = common::state(&pool).await;
    let mut failures = Vec::new();
    for s in load_all() {
        failures.extend(check(&s, &postgres::rows(&state, &pool, &s).await));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

fn parse(yaml: &str) -> Scenario {
    serde_saphyr::from_str(yaml).unwrap_or_else(|e| panic!("{e}\n{yaml}"))
}

/// Every figure of `Expect`; a number after `=` is moved by `bumped`.
const EVERY_FIGURE: &str = "
name: every figure
description: one person owes and is owed in two currencies
start_date: 2026-01-01
accounts:
  - {alias: bank, kind: bank, currency: KRW, cash_scope: true, opening_balance: 1000}
  - {alias: cash, kind: cash, currency: KRW, cash_scope: true, opening_balance: 200}
  - {alias: wallet, kind: wallet, currency: KRW, cash_scope: true, opening_balance: 300, opened_on: 2026-02-05}
  - {alias: other, kind: other_asset, currency: KRW, opening_balance: 400}
  - {alias: card, kind: credit_card, currency: KRW, opening_balance: 50}
  - {alias: cny, kind: bank, currency: CNY, cash_scope: true, opening_balance: 100}
people:
  - {alias: friend_a, owes_me: 70}
  - {alias: friend_b, i_owe: 90}
events:
  - {type: income,   date: 2026-02-02, amount: 500, to: bank, source: salary}
  - {type: expense,  date: 2026-02-03, amount: 30, from: cash, category: food}
  - {type: expense,  date: 2026-02-04, amount: 20, from: card, category: coffee}
  - {type: transfer, date: 2026-02-10, amount: 11, from: bank, to: wallet}
  - {type: lend,     date: 2026-02-11, amount: 8, from: cny, person: friend_a}
  - {type: borrow,   date: 2026-02-12, amount: 6, to: cny, person: friend_b}
expect:
  - period: {from: 2026-02-01, to: 2026-02-28}
    balances: {bank: =1489, cash: =170, wallet: =311, other: =400, card: =70}
    receivables: {friend_a: =70}
    payables: {friend_b: =90}
    opening_cash: =1200
    accounts_added: =300
    cash_inflow: =500
    cash_outflow: =30
    net_cash_flow: =470
    closing_cash: =1970
    cash_rows: {income.salary: =500, expense.living: =30}
    income_total: =500
    consumption_total: =50
    consumption_by_category: {food: =30, coffee: =20}
    net_worth: =2280
  - period: {from: 2026-02-01, to: 2026-02-28}
    currency: CNY
    balances: {cny: =98}
    receivables: {friend_a: =8}
    payables: {friend_b: =6}
    opening_cash: =100
    accounts_added: =0
    cash_inflow: =6
    cash_outflow: =8
    net_cash_flow: =-2
    closing_cash: =98
    cash_rows: {borrowed: =6, lent: =8}
    income_total: =0
    consumption_total: =0
    net_worth: =100
";

fn bumped(template: &str, by: i64) -> String {
    let mut parts = template.split('=');
    let mut yaml = parts.next().unwrap().to_owned();
    for part in parts {
        let end = part.find(|c: char| c != '-' && !c.is_ascii_digit());
        let (number, rest) = part.split_at(end.unwrap());
        yaml += &format!("{}{rest}", number.parse::<i64>().unwrap() + by);
    }
    yaml
}

#[test]
fn check_detects_every_wrong_figure() {
    let totals = [
        "opening_cash",
        "accounts_added",
        "cash_inflow",
        "cash_outflow",
        "net_cash_flow",
        "closing_cash",
        "income_total",
        "consumption_total",
        "net_worth",
    ];
    let listed = [
        (
            "KRW",
            &[
                "balances.bank",
                "balances.cash",
                "balances.wallet",
                "balances.other",
                "balances.card",
                "receivables.friend_a",
                "payables.friend_b",
                "cash_rows.income.salary",
                "cash_rows.expense.living",
                "consumption_by_category.food",
                "consumption_by_category.coffee",
            ][..],
        ),
        (
            "CNY",
            &[
                "balances.cny",
                "receivables.friend_a",
                "payables.friend_b",
                "cash_rows.borrowed",
                "cash_rows.lent",
            ],
        ),
    ];
    let mut every: Vec<String> = listed
        .iter()
        .flat_map(|(currency, fields)| {
            fields
                .iter()
                .chain(&totals)
                .map(move |field| format!("{currency} {field}"))
        })
        .collect();
    every.sort();

    let right = parse(&bumped(EVERY_FIGURE, 0));
    let rows = in_memory::rows(&right);
    assert_eq!(check(&right, &rows), Vec::<String>::new());
    for by in [1, -1] {
        let failures = check(&parse(&bumped(EVERY_FIGURE, by)), &rows);
        // "file: from..to CUR field: expected .., actual .."
        let mut reported: Vec<&str> = failures
            .iter()
            .map(|f| f.split(": ").nth(1).unwrap().split_once(' ').unwrap().1)
            .collect();
        reported.sort();
        assert_eq!(reported, every, "by {by}");
    }
}

/// A row that the block does not list is reported too.
#[test]
fn cash_rows_are_complete() {
    let yaml = bumped(EVERY_FIGURE, 0).replace("borrowed: 6, ", "");
    let scenario = parse(&yaml);
    let failures = check(&scenario, &in_memory::rows(&scenario));
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].ends_with("cash_rows.borrowed: expected 0, actual 600"));
}

#[test]
fn living_includes_its_children() {
    let keys = [
        "living",
        "food",
        "coffee",
        "household",
        "entertainment",
        "clothing",
    ];
    // Six different amounts, so no missing key can be made up by another.
    let events: String = keys
        .iter()
        .enumerate()
        .map(|(i, key)| {
            format!(
                "  - {{type: expense, date: 2026-01-05, amount: {}, from: bank, category: {key}}}\n",
                1 << i
            )
        })
        .collect();
    let scenario = parse(&format!(
        "name: living\ndescription: living\nstart_date: 2026-01-01\n\
         accounts: [{{alias: bank, kind: bank, currency: KRW, opening_balance: 0}}]\n\
         events:\n{events}\
         expect: [{{period: {{from: 2026-01-01, to: 2026-01-31}}, \
         consumption_by_category: {{living: 63}}}}]\n"
    ));
    let failures = check(&scenario, &in_memory::rows(&scenario));
    assert!(failures.is_empty(), "{failures:?}");
}

/// Accounts of the random months: alias, kind, currency.
const ACCOUNTS: [(&str, &str, &str); 11] = [
    ("bank", "bank", "KRW"),
    ("cash", "cash", "KRW"),
    ("wallet", "wallet", "KRW"),
    ("deposit", "deposit", "KRW"),
    ("card", "credit_card", "KRW"),
    ("loan", "loan", "KRW"),
    ("cny", "bank", "CNY"),
    ("cny_other", "other_asset", "CNY"),
    ("cny_card", "credit_card", "CNY"),
    ("usd", "cash", "USD"),
    ("vnd", "bank", "VND"),
];
const CURRENCIES: [&str; 4] = ["KRW", "CNY", "USD", "VND"];

fn date(month: u8, day: u8) -> Date {
    Date::from_calendar_date(2026, Month::try_from(month).unwrap(), day).unwrap()
}

fn pick<'a, T>(rng: &mut StdRng, from: &'a [T]) -> Option<&'a T> {
    (!from.is_empty()).then(|| &from[rng.random_range(0..from.len())])
}

/// Three months of random events as scenario YAML, so the reader and the mapping are used too.
fn random_months(rng: &mut StdRng) -> String {
    let mut yaml = String::from(
        "name: random\ndescription: random\nstart_date: 2026-01-01\nexpect: []\n\
         people: [{alias: friend_a, owes_me: 700}, {alias: friend_b, i_owe: 900}]\naccounts:\n",
    );
    // Some accounts are opened later, often on the first day of a month.
    let opened = ACCOUNTS.map(|(alias, kind, currency)| {
        let on = if rng.random_bool(0.4) {
            let day = if rng.random_bool(0.5) {
                1
            } else {
                rng.random_range(2..=28)
            };
            date(rng.random_range(1..=3), day)
        } else {
            date(1, 1)
        };
        let scope = matches!(kind, "bank" | "cash" | "wallet") && rng.random_bool(0.8);
        let opening = rng.random_range(-1_000..=100_000);
        yaml += &format!(
            "  - {{alias: {alias}, kind: {kind}, currency: {currency}, cash_scope: {scope}, \
             opening_balance: {opening}, opened_on: {on}}}\n"
        );
        on
    });
    yaml += "events:\n";

    let mut days: Vec<Date> = (0..40)
        .map(|_| date(rng.random_range(1..=3), rng.random_range(1..=28)))
        .collect();
    days.sort();
    // id, currency and whether it was pay_for, of every purchase so far.
    let mut purchases: Vec<(usize, &str, bool)> = Vec::new();
    for (i, day) in days.into_iter().enumerate() {
        let open: Vec<(&str, &str, &str)> = ACCOUNTS
            .into_iter()
            .zip(opened)
            .filter(|&(_, on)| on <= day)
            .map(|(account, _)| account)
            .collect();
        let of = |kinds: &[&str]| -> Vec<(&str, &str)> {
            open.iter()
                .filter(|a| kinds.contains(&a.1))
                .map(|a| (a.0, a.2))
                .collect()
        };
        let assets = of(&["bank", "cash", "wallet", "deposit", "other_asset"]);
        let cards = of(&["credit_card"]);
        let payers = [assets.clone(), cards.clone()].concat();
        let Some(&(asset, currency)) = pick(rng, &assets) else {
            continue;
        };
        let &(payer, payer_currency) = pick(rng, &payers).unwrap();
        let same = |list: &[(&'static str, &'static str)], currency: &str| {
            list.iter()
                .filter(|a| a.1 == currency)
                .map(|a| a.0)
                .collect::<Vec<_>>()
        };
        let person = *pick(rng, &["friend_a", "friend_b"]).unwrap();
        let x = rng.random_range(2..=50_000);
        let part = rng.random_range(1..x);
        let extra = rng.random_bool(0.5);
        let fee = if extra {
            format!(", fee: {part}")
        } else {
            String::new()
        };
        let debt = match pick(rng, &same(&of(&["loan"]), currency)) {
            Some(loan) if extra => format!("loan: {loan}"),
            _ => format!("person: {person}"),
        };
        let event = match rng.random_range(0..16) {
            0 => format!("income, amount: {x}, to: {asset}, source: salary"),
            1 => {
                purchases.push((i, payer_currency, false));
                let category = if extra { ", category: food" } else { "" };
                format!("expense, id: e{i}, amount: {x}, from: {payer}{category}")
            }
            2 => {
                let Some(&(card, c)) = pick(rng, &cards) else {
                    continue;
                };
                let Some(from) = pick(rng, &same(&assets, c)).copied() else {
                    continue;
                };
                format!("card_payment, amount: {x}, card: {card}, from: {from}")
            }
            3 => {
                let Some(&(card, _)) = pick(rng, &cards) else {
                    continue;
                };
                format!("card_fee, amount: {x}, card: {card}")
            }
            4 => {
                let mut others = same(&assets, currency);
                others.retain(|&a| a != asset);
                let Some(to) = pick(rng, &others) else {
                    continue;
                };
                format!("transfer, amount: {x}, from: {asset}, to: {to}{fee}")
            }
            5 => format!("lend, amount: {x}, from: {asset}, person: {person}"),
            6 => format!("collect, amount: {x}, to: {asset}, person: {person}"),
            7 => format!("borrow, amount: {x}, to: {asset}, {debt}"),
            8 => {
                let interest = if extra {
                    format!(", interest: {part}")
                } else {
                    String::new()
                };
                format!("repay, principal: {x}{interest}, from: {asset}, {debt}")
            }
            9 => {
                purchases.push((i, payer_currency, false));
                format!(
                    "shared_expense, id: e{i}, total: {x}, my_share: {part}, from: {payer}, \
                     category: coffee, person: {person}"
                )
            }
            10 => {
                purchases.push((i, payer_currency, true));
                format!("pay_for, id: e{i}, amount: {x}, from: {payer}, person: {person}")
            }
            11 => {
                let Some(&(of, c, paid_for)) = pick(rng, &purchases) else {
                    continue;
                };
                let Some(to) = pick(rng, &same(&payers, c)).copied() else {
                    continue;
                };
                let others = if extra && !paid_for {
                    format!(", others_part: {part}, person: {person}")
                } else {
                    String::new()
                };
                format!("refund, amount: {x}, to: {to}, refund_of: e{of}{others}")
            }
            kind @ (12 | 13) => {
                let Some(deposit) = pick(rng, &same(&of(&["deposit"]), "KRW")).copied() else {
                    continue;
                };
                if currency != "KRW" || asset == deposit {
                    continue;
                }
                if kind == 12 {
                    format!("deposit_paid, amount: {x}, from: {asset}, deposit: {deposit}")
                } else {
                    format!("deposit_returned, amount: {x}, to: {asset}, deposit: {deposit}")
                }
            }
            14 => {
                let others: Vec<_> = assets.iter().filter(|a| a.1 != currency).collect();
                let Some(&&(to, _)) = pick(rng, &others) else {
                    continue;
                };
                format!(
                    "exchange, from: {asset}, from_amount: {x}, to: {to}, to_amount: {part}{fee}"
                )
            }
            _ => {
                let account = pick(rng, &open).unwrap().0;
                let amount = if extra { x } else { -x };
                format!("adjustment, account: {account}, amount: {amount}, reason: random")
            }
        };
        yaml += &format!("  - {{date: {day}, type: {event}}}\n");
    }
    yaml
}

#[test]
fn cash_identity_holds_for_random_months() {
    let months = [
        (date(1, 1), date(1, 31)),
        (date(2, 1), date(2, 28)),
        (date(3, 1), date(3, 31)),
    ];
    let mut rng = StdRng::seed_from_u64(143);
    let mut event_types = HashSet::new();
    for run in 0..200 {
        let scenario = parse(&random_months(&mut rng));
        let rows = in_memory::rows(&scenario);
        event_types.extend(rows.iter().map(|r| r.event_type.clone()));
        for currency in CURRENCIES {
            let mut previous = None;
            for (from, to) in months {
                let at = format!("run {run}, {currency} from {from}");
                let c = cash(&rows, from, to, currency);
                let net = c.inflow - c.outflow;
                assert_eq!(c.closing, c.opening + c.added + net, "{at}");
                let table = cash_rows(&rows, from, to, currency);
                assert!(table.values().all(|&amount| amount > 0), "{at}: {table:?}");
                assert_eq!(table.values().sum::<i64>(), c.inflow + c.outflow, "{at}");
                // Entries balance, so what is owned mirrors the other accounts.
                let others: i64 = rows
                    .iter()
                    .filter(|r| r.date <= to && r.currency == currency)
                    .filter(|r| matches!(r.kind, Kind::Income | Kind::Expense | Kind::Equity))
                    .map(|r| r.amount_minor)
                    .sum();
                assert_eq!(net_worth(&rows, to, currency), -others, "{at}");
                if let Some(previous) = previous {
                    // Only accounts opened on the first day join the opening (decision 0003, Q2).
                    let joined: i64 = scenario
                        .accounts
                        .iter()
                        .filter(|a| a.cash_scope && a.currency == currency)
                        .filter(|a| a.opened_on == Some(from))
                        .map(|a| a.opening_balance.minor(currency))
                        .sum();
                    assert_eq!(c.opening, previous + joined, "{at}");
                }
                previous = Some(c.closing);
            }
        }
    }
    // 16 event types and opening_balance.
    assert_eq!(event_types.len(), 17, "{event_types:?}");
}

/// The reports against `figures.rs`, on ledgers that nobody wrote by hand.
#[sqlx::test]
async fn random_ledgers_match_the_reports(pool: PgPool) {
    let state = common::state(&pool).await;
    let mut rng = StdRng::seed_from_u64(5);
    for run in 0..3 {
        let blocks = "expect:
  - {period: {from: 2026-01-01, to: 2026-01-31}}
  - {period: {from: 2026-02-01, to: 2026-02-28}}
  - {period: {from: 2026-03-01, to: 2026-03-31}}";
        let scenario = Scenario {
            file: format!("random-{run}"),
            ..parse(&random_months(&mut rng).replace("expect: []", blocks))
        };
        // Compares every report for every block.
        postgres::rows(&state, &pool, &scenario).await;
    }
}
