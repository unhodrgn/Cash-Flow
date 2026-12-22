//! The request behind an entry: what the user typed, and how to get it back from the postings.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{Kind, Money};

/// Amounts are positive, except an adjustment's.
#[derive(Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventInput {
    Income {
        to: Uuid,
        source: String,
        amount: Money,
    },
    /// Exactly one of `from`, `paid_by` and `forgiven`.
    Expense {
        from: Option<Uuid>,
        /// A counterparty who paid for the user.
        paid_by: Option<Uuid>,
        /// A counterparty who will not pay back what they owe; needs a `category`.
        forgiven: Option<Uuid>,
        /// Without one the entry is `to_confirm`.
        category: Option<String>,
        amount: Money,
    },
    CardPayment {
        card: Uuid,
        from: Uuid,
        amount: Money,
    },
    CardFee {
        card: Uuid,
        amount: Money,
    },
    Transfer {
        from: Uuid,
        to: Uuid,
        amount: Money,
        fee: Option<Money>,
    },
    Lend {
        from: Uuid,
        counterparty_id: Uuid,
        amount: Money,
    },
    Collect {
        to: Uuid,
        counterparty_id: Uuid,
        amount: Money,
    },
    /// Either `counterparty_id` or `loan`.
    Borrow {
        to: Uuid,
        counterparty_id: Option<Uuid>,
        loan: Option<Uuid>,
        amount: Money,
    },
    /// Either `counterparty_id` or `loan`.
    Repay {
        from: Uuid,
        counterparty_id: Option<Uuid>,
        loan: Option<Uuid>,
        principal: Money,
        interest: Option<Money>,
    },
    SharedExpense {
        from: Uuid,
        category: Option<String>,
        /// The whole bill; the user's part is what `others` leave.
        amount: Money,
        others: Vec<OtherShare>,
    },
    PayFor {
        from: Uuid,
        counterparty_id: Uuid,
        amount: Money,
    },
    Refund {
        to: Uuid,
        amount: Money,
        refund_of: Option<Uuid>,
        category: Option<String>,
        /// The friends' part.
        others: Option<Vec<OtherShare>>,
    },
    DepositPaid {
        from: Uuid,
        deposit: Uuid,
        amount: Money,
    },
    DepositReturned {
        to: Uuid,
        deposit: Uuid,
        amount: Money,
    },
    Exchange {
        from: Uuid,
        from_amount: Money,
        to: Uuid,
        to_amount: Money,
        fee: Option<Money>,
    },
    /// An account's own opening balance goes through `POST /accounts`.
    OpeningBalance {
        counterparty_id: Uuid,
        direction: Direction,
        amount: Money,
    },
    Adjustment {
        account: Uuid,
        /// The signed change of the shown balance.
        amount: Money,
    },
}

#[derive(Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OtherShare {
    pub counterparty_id: Uuid,
    pub amount: Money,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    OwedToMe,
    OwedByMe,
}

/// A posting with what identifies its account.
pub struct Line {
    pub account_id: Uuid,
    pub kind: Kind,
    pub category_key: Option<String>,
    pub counterparty_id: Option<Uuid>,
    pub amount: Money,
}

/// The purchase a refund links to.
pub struct RefundOf {
    pub id: Uuid,
    /// The purchase has an expense posting.
    pub has_category: bool,
}

/// The request that gives these postings; `None` for an own account's opening balance.
///
/// Lines are told apart by kind, then sign. A refund's `others` is always a list.
pub fn event_of(
    event_type: &str,
    lines: &[Line],
    refund_of: Option<RefundOf>,
) -> Option<EventInput> {
    let line = |up: bool, is: fn(Kind) -> bool| {
        lines
            .iter()
            .find(|l| (l.amount.amount_minor > 0) == up && is(l.kind))
    };
    let of = |kind: Kind| lines.iter().find(|l| l.kind == kind);
    let person_of = |kind: Kind| of(kind).and_then(|l| l.counterparty_id);
    let own_up = line(true, Kind::is_own);
    let own_down = line(false, Kind::is_own);
    let to = own_up.map(|l| l.account_id);
    let from = own_down.map(|l| l.account_id);
    let expense = of(Kind::Expense);
    let category = expense.and_then(|l| l.category_key.clone());
    let person = lines.iter().find_map(|l| l.counterparty_id);
    let others = || {
        lines
            .iter()
            .filter(|l| l.kind == Kind::Receivable)
            .filter_map(|l| {
                Some(OtherShare {
                    counterparty_id: l.counterparty_id?,
                    amount: size(l),
                })
            })
            .collect()
    };

    Some(match event_type {
        "income" => EventInput::Income {
            to: to?,
            source: of(Kind::Income)?.category_key.clone()?,
            amount: size(own_up?),
        },
        "expense" => EventInput::Expense {
            from,
            paid_by: person_of(Kind::Payable),
            forgiven: person_of(Kind::Receivable),
            category,
            amount: size(expense?),
        },
        "card_payment" => EventInput::CardPayment {
            card: to?,
            from: from?,
            amount: size(own_up?),
        },
        "card_fee" => EventInput::CardFee {
            card: from?,
            amount: size(expense?),
        },
        "transfer" => EventInput::Transfer {
            from: from?,
            to: to?,
            amount: size(own_up?),
            fee: expense.map(size),
        },
        "lend" => EventInput::Lend {
            from: from?,
            counterparty_id: person?,
            amount: size(own_down?),
        },
        "collect" => EventInput::Collect {
            to: to?,
            counterparty_id: person?,
            amount: size(own_up?),
        },
        // A loan is one of the user's own accounts, so it is the other own line.
        "borrow" => EventInput::Borrow {
            to: to?,
            counterparty_id: person,
            loan: from,
            amount: size(own_up?),
        },
        "repay" => EventInput::Repay {
            from: from?,
            counterparty_id: person,
            loan: to,
            principal: size(line(true, Kind::is_debt)?),
            interest: expense.map(size),
        },
        "shared_expense" => EventInput::SharedExpense {
            from: from?,
            category,
            amount: size(own_down?),
            others: others(),
        },
        "pay_for" => EventInput::PayFor {
            from: from?,
            counterparty_id: person?,
            amount: size(own_down?),
        },
        "refund" => EventInput::Refund {
            to: to?,
            amount: size(own_up?),
            // The purchase's category is not sent with the request.
            category: category.filter(|_| !refund_of.as_ref().is_some_and(|r| r.has_category)),
            refund_of: refund_of.map(|r| r.id),
            others: Some(others()),
        },
        "deposit_paid" => EventInput::DepositPaid {
            from: from?,
            deposit: to?,
            amount: size(own_up?),
        },
        "deposit_returned" => EventInput::DepositReturned {
            to: to?,
            deposit: from?,
            amount: size(own_up?),
        },
        "exchange" => EventInput::Exchange {
            from: from?,
            // Not the own line: the fee has one too.
            from_amount: size(line(true, |k| k == Kind::Equity)?),
            to: to?,
            to_amount: size(own_up?),
            fee: expense.map(size),
        },
        "opening_balance" => EventInput::OpeningBalance {
            counterparty_id: person?,
            direction: match of(Kind::Receivable) {
                Some(_) => Direction::OwedToMe,
                None => Direction::OwedByMe,
            },
            amount: size(lines.first()?),
        },
        "adjustment" => {
            let own = own_up.or(own_down)?;
            let mut amount = own.amount.clone();
            if own.kind.is_debt() {
                amount.amount_minor = -amount.amount_minor;
            }
            EventInput::Adjustment {
                account: own.account_id,
                amount,
            }
        }
        _ => return None,
    })
}

/// The amount without its sign, as a request has it.
fn size(line: &Line) -> Money {
    Money {
        amount_minor: line.amount.amount_minor.abs(),
        currency: line.amount.currency.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Account, Entry, RuleError, Share, events};

    const CARD: u128 = 3;
    const MINH: u128 = 106;

    fn krw(amount_minor: i64) -> Money {
        Money {
            amount_minor,
            currency: "KRW".into(),
        }
    }

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// An account with its category key or the person's id.
    struct Acc(Account, Option<&'static str>, Option<Uuid>);

    fn acc(n: u128, kind: Kind, currency: &str) -> Acc {
        let account = Account {
            id: id(n),
            kind,
            currency: currency.into(),
        };
        Acc(account, None, None)
    }

    fn key(n: u128, kind: Kind, currency: &str, key: &'static str) -> Acc {
        Acc(acc(n, kind, currency).0, Some(key), None)
    }

    /// Account `n` of person `100 + n`.
    fn person(n: u128, kind: Kind) -> Acc {
        Acc(acc(n, kind, "KRW").0, None, Some(id(100 + n)))
    }

    fn other(n: u128, amount: i64) -> OtherShare {
        OtherShare {
            counterparty_id: id(n),
            amount: krw(amount),
        }
    }

    #[test]
    fn event_of_inverts_every_constructor() {
        let accounts = [
            acc(1, Kind::Bank, "KRW"),
            acc(2, Kind::Cash, "KRW"),
            acc(CARD, Kind::CreditCard, "KRW"),
            acc(4, Kind::Loan, "KRW"),
            acc(5, Kind::Deposit, "KRW"),
            person(6, Kind::Receivable),
            person(7, Kind::Receivable),
            person(8, Kind::Receivable),
            person(9, Kind::Payable),
            key(10, Kind::Expense, "KRW", "food"),
            key(11, Kind::Expense, "KRW", "fees_interest"),
            key(12, Kind::Expense, "KRW", "uncategorised"),
            key(13, Kind::Income, "KRW", "salary"),
            key(14, Kind::Equity, "KRW", "fx_trading"),
            acc(15, Kind::Bank, "CNY"),
            key(16, Kind::Equity, "CNY", "fx_trading"),
            key(17, Kind::Expense, "CNY", "fees_interest"),
        ];
        let [
            Acc(bank, ..),
            Acc(cash, ..),
            Acc(card, ..),
            Acc(loan, ..),
            Acc(deposit, ..),
            Acc(minh, ..),
            Acc(lan, ..),
            Acc(hoa, ..),
            Acc(owed, ..),
            Acc(food, ..),
            Acc(fees, ..),
            Acc(unsorted, ..),
            Acc(salary, ..),
            Acc(equity, ..),
            Acc(cny, ..),
            Acc(equity_cny, ..),
            Acc(fees_cny, ..),
        ] = &accounts;
        let (x, y, fee) = (&krw(100), &krw(30), &krw(5));
        let yuan = |amount_minor| Money {
            amount_minor,
            currency: "CNY".into(),
        };
        let part = |account| Share { account, amount: y };
        let charge = || {
            Some(Share {
                account: fees,
                amount: fee,
            })
        };
        let bought = |has_category| {
            Some(RefundOf {
                id: id(50),
                has_category,
            })
        };
        let spent = |from, paid_by, forgiven, category: &str| EventInput::Expense {
            from,
            paid_by,
            forgiven,
            category: Some(category.into()),
            amount: krw(100),
        };
        let transfer = |fee| EventInput::Transfer {
            from: bank.id,
            to: cash.id,
            amount: krw(100),
            fee,
        };
        let borrow = |counterparty_id, loan| EventInput::Borrow {
            to: bank.id,
            counterparty_id,
            loan,
            amount: krw(100),
        };
        let repay = |counterparty_id, loan, interest| EventInput::Repay {
            from: bank.id,
            counterparty_id,
            loan,
            principal: krw(100),
            interest,
        };
        let shared = |others| EventInput::SharedExpense {
            from: bank.id,
            category: Some("food".into()),
            amount: krw(100),
            others,
        };
        let refund = |to, refund_of, category: Option<&str>, others| EventInput::Refund {
            to,
            amount: krw(100),
            refund_of,
            category: category.map(Into::into),
            others: Some(others),
        };
        let exchange = |fee| EventInput::Exchange {
            from: cny.id,
            from_amount: yuan(50),
            to: bank.id,
            to_amount: krw(100),
            fee,
        };
        let opening = |counterparty_id, direction| EventInput::OpeningBalance {
            counterparty_id,
            direction,
            amount: krw(100),
        };
        let adjustment = |account, amount| EventInput::Adjustment {
            account,
            amount: krw(amount),
        };
        let minh_id = id(MINH);
        let swap = |fee| events::exchange(cny, &yuan(50), bank, x, equity_cny, equity, fee);

        type Case = (Result<Entry, RuleError>, Option<RefundOf>, EventInput);
        let cases: Vec<Case> = vec![
            (
                events::income(bank, salary, x),
                None,
                EventInput::Income {
                    to: bank.id,
                    source: "salary".into(),
                    amount: krw(100),
                },
            ),
            (
                events::expense(card, food, x),
                None,
                spent(Some(card.id), None, None, "food"),
            ),
            (
                events::expense(bank, unsorted, x),
                None,
                spent(Some(bank.id), None, None, "uncategorised"),
            ),
            (
                events::expense(owed, food, x),
                None,
                spent(None, Some(id(109)), None, "food"),
            ),
            (
                events::expense(minh, food, x),
                None,
                spent(None, None, Some(minh_id), "food"),
            ),
            (
                events::card_payment(card, bank, x),
                None,
                EventInput::CardPayment {
                    card: card.id,
                    from: bank.id,
                    amount: krw(100),
                },
            ),
            (
                events::card_fee(card, fees, x),
                None,
                EventInput::CardFee {
                    card: card.id,
                    amount: krw(100),
                },
            ),
            (events::transfer(bank, cash, x, None), None, transfer(None)),
            (
                events::transfer(bank, cash, x, charge()),
                None,
                transfer(Some(krw(5))),
            ),
            (
                events::lend(bank, minh, x),
                None,
                EventInput::Lend {
                    from: bank.id,
                    counterparty_id: minh_id,
                    amount: krw(100),
                },
            ),
            (
                events::collect(bank, minh, x),
                None,
                EventInput::Collect {
                    to: bank.id,
                    counterparty_id: minh_id,
                    amount: krw(100),
                },
            ),
            (
                events::borrow(bank, owed, x),
                None,
                borrow(Some(id(109)), None),
            ),
            (
                events::borrow(bank, loan, x),
                None,
                borrow(None, Some(loan.id)),
            ),
            (
                events::repay(bank, owed, x, None),
                None,
                repay(Some(id(109)), None, None),
            ),
            (
                events::repay(bank, owed, x, charge()),
                None,
                repay(Some(id(109)), None, Some(krw(5))),
            ),
            (
                events::repay(bank, loan, x, None),
                None,
                repay(None, Some(loan.id), None),
            ),
            (
                events::repay(bank, loan, x, charge()),
                None,
                repay(None, Some(loan.id), Some(krw(5))),
            ),
            (
                events::shared_expense(bank, food, x, &[part(minh), part(lan), part(hoa)]),
                None,
                shared(vec![other(MINH, 30), other(107, 30), other(108, 30)]),
            ),
            (
                events::pay_for(card, minh, x),
                None,
                EventInput::PayFor {
                    from: card.id,
                    counterparty_id: minh_id,
                    amount: krw(100),
                },
            ),
            (
                events::refund(card, Some(food), x, &[]),
                None,
                refund(card.id, None, Some("food"), vec![]),
            ),
            (
                events::refund(bank, Some(food), x, &[]),
                bought(true),
                refund(bank.id, Some(id(50)), None, vec![]),
            ),
            (
                events::refund(bank, Some(food), x, &[part(minh), part(lan)]),
                bought(true),
                refund(
                    bank.id,
                    Some(id(50)),
                    None,
                    vec![other(MINH, 30), other(107, 30)],
                ),
            ),
            // Of a `pay_for`, which has no category of its own.
            (
                events::refund(bank, Some(food), x, &[part(minh)]),
                bought(false),
                refund(bank.id, Some(id(50)), Some("food"), vec![other(MINH, 30)]),
            ),
            (
                events::refund(bank, None, y, &[part(minh)]),
                bought(false),
                EventInput::Refund {
                    to: bank.id,
                    amount: krw(30),
                    refund_of: Some(id(50)),
                    category: None,
                    others: Some(vec![other(MINH, 30)]),
                },
            ),
            (
                events::deposit_paid(bank, deposit, x),
                None,
                EventInput::DepositPaid {
                    from: bank.id,
                    deposit: deposit.id,
                    amount: krw(100),
                },
            ),
            (
                events::deposit_returned(bank, deposit, x),
                None,
                EventInput::DepositReturned {
                    to: bank.id,
                    deposit: deposit.id,
                    amount: krw(100),
                },
            ),
            (swap(None), None, exchange(None)),
            (
                swap(Some(Share {
                    account: fees_cny,
                    amount: &yuan(2),
                })),
                None,
                exchange(Some(yuan(2))),
            ),
            (
                events::opening_balance(minh, equity, x),
                None,
                opening(minh_id, Direction::OwedToMe),
            ),
            (
                events::opening_balance(owed, equity, x),
                None,
                opening(id(109), Direction::OwedByMe),
            ),
            (
                events::adjustment(bank, equity, x),
                None,
                adjustment(bank.id, 100),
            ),
            (
                events::adjustment(bank, equity, &krw(-100)),
                None,
                adjustment(bank.id, -100),
            ),
            (
                events::adjustment(card, equity, x),
                None,
                adjustment(card.id, 100),
            ),
            (
                events::adjustment(card, equity, &krw(-100)),
                None,
                adjustment(card.id, -100),
            ),
        ];
        let lines = |entry: &Entry| -> Vec<Line> {
            let line = |p: &crate::domain::Posting| {
                let Acc(account, key, person) =
                    accounts.iter().find(|a| a.0.id == p.account_id).unwrap();
                Line {
                    account_id: p.account_id,
                    kind: account.kind,
                    category_key: key.map(Into::into),
                    counterparty_id: *person,
                    amount: Money {
                        amount_minor: p.amount_minor,
                        currency: p.currency.clone(),
                    },
                }
            };
            entry.postings().iter().map(line).collect()
        };
        for (entry, refund_of, event) in cases {
            let entry = entry.unwrap();
            let found = event_of(entry.event_type(), &lines(&entry), refund_of);
            assert_eq!(found, Some(event), "{}", entry.event_type());
        }

        // An own account's opening balance is edited on the account.
        for account in [bank, card] {
            let entry = events::opening_balance(account, equity, x).unwrap();
            assert_eq!(event_of(entry.event_type(), &lines(&entry), None), None);
        }
    }
}
