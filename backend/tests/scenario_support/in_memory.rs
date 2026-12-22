//! Replays a scenario through the domain constructors, without a database.

use std::collections::HashMap;

use cashflow_api::domain::categories::{self, BALANCE_ADJUSTMENT, FX_TRADING, OPENING_BALANCE};
use cashflow_api::domain::{Account, Entry, Kind, Money, RuleError, Share, events};
use time::Date;
use uuid::Uuid;

use super::figures::Row;
use super::format::{Amount, Event, Scenario, kind};

fn money(amount: &Amount, currency: &str) -> Money {
    Money {
        amount_minor: amount.minor(currency),
        currency: currency.into(),
    }
}

/// What a later refund needs to know about its purchase.
enum Purchase<'a> {
    /// An expense or a shared bill, by its category.
    Own(&'a str),
    /// `pay_for`, by the friend: the whole refund is theirs.
    PaidFor(&'a str),
}

/// The accounts, by id and by (kind, alias or person or category key, currency).
#[derive(Default)]
struct Book {
    file: String,
    ids: HashMap<(&'static str, String, String), Uuid>,
    accounts: HashMap<Uuid, (String, Kind, bool)>,
    rows: Vec<Row>,
    entries: usize,
}

impl Book {
    /// The account, created on first use.
    fn account(&mut self, kind: Kind, name: &str, currency: &str) -> Account {
        if matches!(kind, Kind::Income | Kind::Expense) {
            assert!(
                categories::find(kind, name).is_some(),
                "{}: unknown {} key {name}",
                self.file,
                kind.as_str()
            );
        }
        let next = Uuid::from_u128(self.ids.len() as u128 + 1);
        let id = *self
            .ids
            .entry((kind.as_str(), name.into(), currency.into()))
            .or_insert(next);
        self.accounts
            .entry(id)
            .or_insert((name.into(), kind, false));
        Account {
            id,
            kind,
            currency: currency.into(),
        }
    }

    fn record(&mut self, date: Date, entry: Result<Entry, RuleError>, at: &str) {
        let entry = entry.unwrap_or_else(|e| panic!("{at}: {e:?}"));
        for p in entry.postings() {
            let (name, kind, is_cash) = &self.accounts[&p.account_id];
            let kind = *kind;
            self.rows.push(Row {
                entry: self.entries,
                event_type: entry.event_type().into(),
                date,
                account: name.clone(),
                kind,
                is_cash: *is_cash,
                category_key: matches!(kind, Kind::Income | Kind::Expense).then(|| name.clone()),
                currency: p.currency.clone(),
                amount_minor: p.amount_minor,
            });
        }
        self.entries += 1;
    }
}

pub fn rows(scenario: &Scenario) -> Vec<Row> {
    let mut book = Book {
        file: scenario.file.clone(),
        ..Book::default()
    };
    let mut own = HashMap::new();
    for a in &scenario.accounts {
        let account = book.account(kind(a.kind), &a.alias, &a.currency);
        book.accounts.get_mut(&account.id).unwrap().2 = a.cash_scope;
        let balance = money(&a.opening_balance, &a.currency);
        if balance.amount_minor != 0 {
            let equity = book.account(Kind::Equity, OPENING_BALANCE, &a.currency);
            let date = a.opened_on.unwrap_or(scenario.start_date);
            let entry = events::opening_balance(&account, &equity, &balance);
            book.record(date, entry, &format!("{}: {}", scenario.file, a.alias));
        }
        own.insert(a.alias.as_str(), account);
    }
    for p in &scenario.people {
        for (kind, amount) in [(Kind::Receivable, &p.owes_me), (Kind::Payable, &p.i_owe)] {
            let Some(balance) = amount.as_ref().map(|a| money(a, "KRW")) else {
                continue;
            };
            if balance.amount_minor != 0 {
                let account = book.account(kind, &p.alias, "KRW");
                let equity = book.account(Kind::Equity, OPENING_BALANCE, "KRW");
                let entry = events::opening_balance(&account, &equity, &balance);
                let at = format!("{}: {}", scenario.file, p.alias);
                book.record(scenario.start_date, entry, &at);
            }
        }
    }

    let own = |alias: &String| -> &Account { &own[alias.as_str()] };
    let mut purchases = HashMap::<&str, Purchase>::new();
    for (i, event) in scenario.events.iter().enumerate() {
        let at = format!("{}: event {}", scenario.file, i + 1);
        let (date, entry) = match event {
            Event::Income {
                date,
                amount,
                to,
                source,
                ..
            } => {
                let to = own(to);
                let source = book.account(Kind::Income, source, &to.currency);
                let amount = money(amount, &to.currency);
                (date, events::income(to, &source, &amount))
            }
            Event::Expense {
                id,
                date,
                amount,
                from,
                paid_by,
                forgiven,
                category,
            } => {
                let from = match (from, paid_by, forgiven) {
                    (Some(from), None, None) => own(from).clone(),
                    (None, Some(person), None) => book.account(Kind::Payable, person, "KRW"),
                    (None, None, Some(person)) => book.account(Kind::Receivable, person, "KRW"),
                    _ => panic!("{at}: one of from, paid_by, forgiven"),
                };
                let key = category.as_deref().unwrap_or("uncategorised");
                if let Some(id) = id {
                    purchases.insert(id, Purchase::Own(key));
                }
                let category = book.account(Kind::Expense, key, &from.currency);
                let amount = money(amount, &from.currency);
                (date, events::expense(&from, &category, &amount))
            }
            Event::CardPayment {
                date,
                amount,
                card,
                from,
                ..
            } => {
                let card = own(card);
                let amount = money(amount, &card.currency);
                (date, events::card_payment(card, own(from), &amount))
            }
            Event::CardFee {
                date, amount, card, ..
            } => {
                let card = own(card);
                let fees = book.account(Kind::Expense, "fees_interest", &card.currency);
                let amount = money(amount, &card.currency);
                (date, events::card_fee(card, &fees, &amount))
            }
            Event::Transfer {
                date,
                amount,
                from,
                to,
                fee,
                ..
            } => {
                let from = own(from);
                let fees = book.account(Kind::Expense, "fees_interest", &from.currency);
                let fee = fee.as_ref().map(|f| money(f, &from.currency));
                let fee = fee.as_ref().map(|amount| Share {
                    account: &fees,
                    amount,
                });
                let amount = money(amount, &from.currency);
                (date, events::transfer(from, own(to), &amount, fee))
            }
            Event::Lend {
                date,
                amount,
                from,
                person,
                ..
            } => {
                let from = own(from);
                let receivable = book.account(Kind::Receivable, person, &from.currency);
                let amount = money(amount, &from.currency);
                (date, events::lend(from, &receivable, &amount))
            }
            Event::Collect {
                date,
                amount,
                to,
                person,
                ..
            } => {
                let to = own(to);
                let receivable = book.account(Kind::Receivable, person, &to.currency);
                let amount = money(amount, &to.currency);
                (date, events::collect(to, &receivable, &amount))
            }
            Event::Borrow {
                date,
                amount,
                to,
                person,
                loan,
                ..
            } => {
                let to = own(to);
                let debt = match person {
                    Some(person) => book.account(Kind::Payable, person, &to.currency),
                    None => own(loan.as_ref().expect(&at)).clone(),
                };
                let amount = money(amount, &to.currency);
                (date, events::borrow(to, &debt, &amount))
            }
            Event::Repay {
                date,
                principal,
                interest,
                from,
                person,
                loan,
                ..
            } => {
                let from = own(from);
                let debt = match person {
                    Some(person) => book.account(Kind::Payable, person, &from.currency),
                    None => own(loan.as_ref().expect(&at)).clone(),
                };
                let fees = book.account(Kind::Expense, "fees_interest", &from.currency);
                let interest = interest.as_ref().map(|i| money(i, &from.currency));
                let interest = interest.as_ref().map(|amount| Share {
                    account: &fees,
                    amount,
                });
                let principal = money(principal, &from.currency);
                (date, events::repay(from, &debt, &principal, interest))
            }
            Event::SharedExpense {
                id,
                date,
                total,
                my_share,
                from,
                category,
                person,
            } => {
                let from = own(from);
                if let Some(id) = id {
                    purchases.insert(id, Purchase::Own(category));
                }
                let category = book.account(Kind::Expense, category, &from.currency);
                let receivable = book.account(Kind::Receivable, person, &from.currency);
                let total = money(total, &from.currency);
                let theirs = Money {
                    amount_minor: total.amount_minor - my_share.minor(&from.currency),
                    currency: from.currency.clone(),
                };
                let others = [Share {
                    account: &receivable,
                    amount: &theirs,
                }];
                (
                    date,
                    events::shared_expense(from, &category, &total, &others),
                )
            }
            Event::PayFor {
                id,
                date,
                amount,
                from,
                person,
            } => {
                let from = own(from);
                if let Some(id) = id {
                    purchases.insert(id, Purchase::PaidFor(person));
                }
                let receivable = book.account(Kind::Receivable, person, &from.currency);
                let amount = money(amount, &from.currency);
                (date, events::pay_for(from, &receivable, &amount))
            }
            Event::Refund {
                date,
                amount,
                to,
                refund_of,
                others_part,
                person,
                ..
            } => {
                let to = own(to);
                let amount = money(amount, &to.currency);
                let (category, theirs) = match purchases[refund_of.as_str()] {
                    Purchase::PaidFor(friend) => {
                        assert!(
                            others_part.is_none() && person.is_none(),
                            "{at}: a refund of pay_for takes no others_part or person"
                        );
                        (None, Some((friend, amount.clone())))
                    }
                    Purchase::Own(key) => {
                        let theirs = match (others_part, person) {
                            (Some(part), Some(person)) => {
                                Some((person.as_str(), money(part, &to.currency)))
                            }
                            (None, None) => None,
                            _ => panic!("{at}: others_part and person go together"),
                        };
                        let category = book.account(Kind::Expense, key, &to.currency);
                        (Some(category), theirs)
                    }
                };
                let theirs = theirs.map(|(person, part)| {
                    (book.account(Kind::Receivable, person, &to.currency), part)
                });
                let others: Vec<Share> = theirs
                    .iter()
                    .map(|(account, amount)| Share { account, amount })
                    .collect();
                (
                    date,
                    events::refund(to, category.as_ref(), &amount, &others),
                )
            }
            Event::DepositPaid {
                date,
                amount,
                from,
                deposit,
                ..
            } => {
                let from = own(from);
                let amount = money(amount, &from.currency);
                (date, events::deposit_paid(from, own(deposit), &amount))
            }
            Event::DepositReturned {
                date,
                amount,
                to,
                deposit,
                ..
            } => {
                let to = own(to);
                let amount = money(amount, &to.currency);
                (date, events::deposit_returned(to, own(deposit), &amount))
            }
            Event::Exchange {
                date,
                from,
                from_amount,
                to,
                to_amount,
                fee,
                ..
            } => {
                let (from, to) = (own(from), own(to));
                let equity_from = book.account(Kind::Equity, FX_TRADING, &from.currency);
                let equity_to = book.account(Kind::Equity, FX_TRADING, &to.currency);
                let fees = book.account(Kind::Expense, "fees_interest", &from.currency);
                let fee = fee.as_ref().map(|f| money(f, &from.currency));
                let fee = fee.as_ref().map(|amount| Share {
                    account: &fees,
                    amount,
                });
                let entry = events::exchange(
                    from,
                    &money(from_amount, &from.currency),
                    to,
                    &money(to_amount, &to.currency),
                    &equity_from,
                    &equity_to,
                    fee,
                );
                (date, entry)
            }
            Event::Adjustment {
                date,
                account,
                amount,
                ..
            } => {
                let account = own(account);
                let equity = book.account(Kind::Equity, BALANCE_ADJUSTMENT, &account.currency);
                let amount = money(amount, &account.currency);
                (date, events::adjustment(account, &equity, &amount))
            }
        };
        book.record(*date, entry, &at);
    }
    book.rows
}
