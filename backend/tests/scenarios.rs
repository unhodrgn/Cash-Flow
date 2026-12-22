mod scenario_support;

use std::collections::HashSet;

use scenario_support::format::{Amount, Event, load_all, scenario_files};

/// (id, refund_of, account aliases, person aliases) named by an event.
fn refs<'a>(
    file: &str,
    event: &'a Event,
) -> (Option<&'a str>, Option<&'a str>, Vec<&'a str>, Vec<&'a str>) {
    use Event::*;
    let mut refund_of_id = None;
    let (id, accounts, people) = match event {
        Income { id, to, .. } => (id, vec![to], vec![]),
        Expense { id, from, .. } => (id, vec![from], vec![]),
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
