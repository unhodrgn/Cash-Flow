//! One constructor per event (design §7.3). The function name is the `event_type`; a parameter
//! name is the `field` of the errors about it. Postings are debit positive, credit negative.

use super::{Account, Entry, Kind, MAX_AMOUNT_MINOR, Money, Posting, RuleError, Share};

pub fn income(to: &Account, source: &Account, amount: &Money) -> Result<Entry, RuleError> {
    kind("to", to.kind.is_asset())?;
    kind("source", source.kind == Kind::Income)?;
    let x = positive("amount", amount, &[to, source])?;
    Ok(Entry::new("income", vec![post(to, x), post(source, -x)]))
}

/// `from` may be a person's account: they paid for the user, or will not pay the user back.
pub fn expense(from: &Account, category: &Account, amount: &Money) -> Result<Entry, RuleError> {
    let person = matches!(from.kind, Kind::Receivable | Kind::Payable);
    kind("from", pays(from) || person)?;
    kind("category", category.kind == Kind::Expense)?;
    let x = positive("amount", amount, &[from, category])?;
    Ok(Entry::new(
        "expense",
        vec![post(category, x), post(from, -x)],
    ))
}

pub fn card_payment(card: &Account, from: &Account, amount: &Money) -> Result<Entry, RuleError> {
    kind("card", card.kind == Kind::CreditCard)?;
    kind("from", from.kind.is_asset())?;
    let x = positive("amount", amount, &[card, from])?;
    Ok(Entry::new(
        "card_payment",
        vec![post(card, x), post(from, -x)],
    ))
}

pub fn card_fee(card: &Account, category: &Account, amount: &Money) -> Result<Entry, RuleError> {
    kind("card", card.kind == Kind::CreditCard)?;
    kind("category", category.kind == Kind::Expense)?;
    let x = positive("amount", amount, &[card, category])?;
    Ok(Entry::new(
        "card_fee",
        vec![post(category, x), post(card, -x)],
    ))
}

pub fn transfer(
    from: &Account,
    to: &Account,
    amount: &Money,
    fee: Option<Share>,
) -> Result<Entry, RuleError> {
    kind("from", from.kind.is_asset())?;
    kind("to", to.kind.is_asset())?;
    if from.id == to.id {
        return Err(error("to", "same_account"));
    }
    if from.currency != to.currency {
        return Err(error("to", "currency_mismatch"));
    }
    let x = positive("amount", amount, &[from, to])?;
    let mut postings = vec![post(to, x), post(from, -x)];
    if let Some((category, f)) = charge("fee", fee, from)? {
        postings.extend([post(category, f), post(from, -f)]);
    }
    Ok(Entry::new("transfer", postings))
}

pub fn lend(from: &Account, receivable: &Account, amount: &Money) -> Result<Entry, RuleError> {
    give("lend", from, from.kind.is_asset(), receivable, amount)
}

pub fn collect(to: &Account, receivable: &Account, amount: &Money) -> Result<Entry, RuleError> {
    kind("to", to.kind.is_asset())?;
    kind("receivable", receivable.kind == Kind::Receivable)?;
    let x = positive("amount", amount, &[to, receivable])?;
    Ok(Entry::new(
        "collect",
        vec![post(to, x), post(receivable, -x)],
    ))
}

pub fn borrow(to: &Account, debt: &Account, amount: &Money) -> Result<Entry, RuleError> {
    kind("to", to.kind.is_asset())?;
    kind("debt", owes(debt))?;
    let x = positive("amount", amount, &[to, debt])?;
    Ok(Entry::new("borrow", vec![post(to, x), post(debt, -x)]))
}

pub fn repay(
    from: &Account,
    debt: &Account,
    principal: &Money,
    interest: Option<Share>,
) -> Result<Entry, RuleError> {
    kind("from", from.kind.is_asset())?;
    kind("debt", owes(debt))?;
    let p = positive("principal", principal, &[from, debt])?;
    let interest = charge("interest", interest, from)?;
    // One payment leaves the account: principal and interest share its posting.
    let paid = p + interest.as_ref().map_or(0, |(_, i)| *i);
    let mut postings = vec![post(debt, p), post(from, -paid)];
    postings.extend(interest.map(|(category, i)| post(category, i)));
    Ok(Entry::new("repay", postings))
}

pub fn shared_expense(
    from: &Account,
    category: &Account,
    amount: &Money,
    others: &[Share],
) -> Result<Entry, RuleError> {
    kind("from", pays(from))?;
    kind("category", category.kind == Kind::Expense)?;
    let total = positive("amount", amount, &[from, category])?;
    if others.is_empty() {
        return Err(error("others", "required"));
    }
    let (sum, theirs) = parts(others, &amount.currency)?;
    if sum >= total {
        return Err(error("others", "exceeds_total"));
    }
    let mut postings = vec![post(category, total - sum)];
    postings.extend(theirs.into_iter().map(|(a, x)| post(a, x)));
    postings.push(post(from, -total));
    Ok(Entry::new("shared_expense", postings))
}

pub fn pay_for(from: &Account, receivable: &Account, amount: &Money) -> Result<Entry, RuleError> {
    give("pay_for", from, pays(from), receivable, amount)
}

/// `category` is only needed when part of the refund is the user's own, but is checked whenever given.
pub fn refund(
    to: &Account,
    category: Option<&Account>,
    amount: &Money,
    others: &[Share],
) -> Result<Entry, RuleError> {
    kind("to", pays(to))?;
    let total = positive("amount", amount, &[to])?;
    let (sum, theirs) = parts(others, &amount.currency)?;
    if sum > total {
        return Err(error("others", "exceeds_total"));
    }
    if let Some(category) = category {
        kind("category", category.kind == Kind::Expense)?;
        bounded("amount", amount, &[category])?;
    }
    let mut postings = vec![post(to, total)];
    if sum < total {
        let category = category.ok_or(error("category", "required"))?;
        postings.push(post(category, sum - total));
    }
    postings.extend(theirs.into_iter().map(|(a, x)| post(a, -x)));
    Ok(Entry::new("refund", postings))
}

pub fn deposit_paid(from: &Account, deposit: &Account, amount: &Money) -> Result<Entry, RuleError> {
    kind("from", from.kind.is_asset())?;
    kind("deposit", deposit.kind == Kind::Deposit)?;
    if from.id == deposit.id {
        return Err(error("deposit", "same_account"));
    }
    let x = positive("amount", amount, &[from, deposit])?;
    Ok(Entry::new(
        "deposit_paid",
        vec![post(deposit, x), post(from, -x)],
    ))
}

pub fn deposit_returned(
    to: &Account,
    deposit: &Account,
    amount: &Money,
) -> Result<Entry, RuleError> {
    kind("to", to.kind.is_asset())?;
    kind("deposit", deposit.kind == Kind::Deposit)?;
    if to.id == deposit.id {
        return Err(error("deposit", "same_account"));
    }
    let x = positive("amount", amount, &[to, deposit])?;
    Ok(Entry::new(
        "deposit_returned",
        vec![post(to, x), post(deposit, -x)],
    ))
}

/// The two currencies balance separately, each against its own FX Trading account.
pub fn exchange(
    from: &Account,
    from_amount: &Money,
    to: &Account,
    to_amount: &Money,
    equity_from: &Account,
    equity_to: &Account,
    fee: Option<Share>,
) -> Result<Entry, RuleError> {
    kind("from", from.kind.is_asset())?;
    kind("to", to.kind.is_asset())?;
    kind("equity_from", equity_from.kind == Kind::Equity)?;
    kind("equity_to", equity_to.kind == Kind::Equity)?;
    if from.currency == to.currency {
        return Err(error("to", "same_currency"));
    }
    let out = positive("from_amount", from_amount, &[from, equity_from])?;
    let into = positive("to_amount", to_amount, &[to, equity_to])?;
    let mut postings = vec![
        post(to, into),
        post(equity_to, -into),
        post(equity_from, out),
        post(from, -out),
    ];
    if let Some((category, f)) = charge("fee", fee, from)? {
        postings.extend([post(category, f), post(from, -f)]);
    }
    Ok(Entry::new("exchange", postings))
}

/// `balance` is the shown figure: positive is money owned or owed to the user, and for a card,
/// loan or payable money the user owes.
pub fn opening_balance(
    account: &Account,
    equity: &Account,
    balance: &Money,
) -> Result<Entry, RuleError> {
    let k = account.kind;
    kind(
        "account",
        k.is_own() || matches!(k, Kind::Receivable | Kind::Payable),
    )?;
    shown("opening_balance", "balance", account, equity, balance)
}

/// `amount` is the shown change, signed like [`opening_balance`].
pub fn adjustment(account: &Account, equity: &Account, amount: &Money) -> Result<Entry, RuleError> {
    kind("account", account.kind.is_own())?;
    shown("adjustment", "amount", account, equity, amount)
}

/// Money handed to or for a person, who now owes it.
fn give(
    event_type: &'static str,
    from: &Account,
    from_ok: bool,
    receivable: &Account,
    amount: &Money,
) -> Result<Entry, RuleError> {
    kind("from", from_ok)?;
    kind("receivable", receivable.kind == Kind::Receivable)?;
    let x = positive("amount", amount, &[from, receivable])?;
    Ok(Entry::new(
        event_type,
        vec![post(receivable, x), post(from, -x)],
    ))
}

fn shown(
    event_type: &'static str,
    field: &'static str,
    account: &Account,
    equity: &Account,
    change: &Money,
) -> Result<Entry, RuleError> {
    kind("equity", equity.kind == Kind::Equity)?;
    if change.amount_minor == 0 {
        return Err(error(field, "zero"));
    }
    let x = bounded(field, change, &[account, equity])?;
    let x = if account.kind.is_debt() { -x } else { x };
    Ok(Entry::new(
        event_type,
        vec![post(account, x), post(equity, -x)],
    ))
}

/// The category and amount of a fee or interest paid from `from`.
fn charge<'a>(
    field: &'static str,
    share: Option<Share<'a>>,
    from: &Account,
) -> Result<Option<(&'a Account, i64)>, RuleError> {
    let Some(Share { account, amount }) = share else {
        return Ok(None);
    };
    kind(field, account.kind == Kind::Expense)?;
    let x = positive(field, amount, &[account, from])?;
    Ok(Some((account, x)))
}

type Parts<'a> = Vec<(&'a Account, i64)>;

/// The friends' parts of a shared amount and their sum.
fn parts<'a>(others: &[Share<'a>], currency: &str) -> Result<(i64, Parts<'a>), RuleError> {
    let mut sum = 0_i64;
    let mut theirs = Vec::with_capacity(others.len());
    for &Share { account, amount } in others {
        kind("others", account.kind == Kind::Receivable)?;
        let x = positive("others", amount, &[account])?;
        if amount.currency != currency {
            return Err(error("others", "currency_mismatch"));
        }
        sum = sum.checked_add(x).ok_or(error("others", "exceeds_total"))?;
        theirs.push((account, x));
    }
    Ok((sum, theirs))
}

fn error(field: &'static str, reason: &'static str) -> RuleError {
    RuleError { field, reason }
}

fn kind(field: &'static str, ok: bool) -> Result<(), RuleError> {
    ok.then_some(()).ok_or(error(field, "wrong_kind"))
}

/// Accounts money can be spent from or refunded to.
fn pays(account: &Account) -> bool {
    account.kind.is_asset() || account.kind == Kind::CreditCard
}

/// Accounts that hold borrowed money.
fn owes(account: &Account) -> bool {
    matches!(account.kind, Kind::Payable | Kind::Loan)
}

fn positive(field: &'static str, money: &Money, accounts: &[&Account]) -> Result<i64, RuleError> {
    if money.amount_minor <= 0 {
        return Err(error(field, "not_positive"));
    }
    bounded(field, money, accounts)
}

/// The amount, if it is within the limit and in the currency of every account it goes to.
fn bounded(field: &'static str, money: &Money, accounts: &[&Account]) -> Result<i64, RuleError> {
    if money.amount_minor.unsigned_abs() > MAX_AMOUNT_MINOR.unsigned_abs() {
        return Err(error(field, "too_large"));
    }
    if accounts.iter().any(|a| a.currency != money.currency) {
        return Err(error(field, "currency_mismatch"));
    }
    Ok(money.amount_minor)
}

fn post(account: &Account, amount_minor: i64) -> Posting {
    Posting {
        account_id: account.id,
        amount_minor,
        currency: account.currency.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use rand::{RngExt, SeedableRng, rngs::StdRng};
    use uuid::Uuid;

    use super::*;
    use crate::domain::categories::{self, DEFAULT_CATEGORIES};

    fn acct(id: u128, kind: Kind, currency: &str) -> Account {
        Account {
            id: Uuid::from_u128(id),
            kind,
            currency: currency.into(),
        }
    }

    fn money(amount_minor: i64, currency: &str) -> Money {
        Money {
            amount_minor,
            currency: currency.into(),
        }
    }

    fn krw(amount_minor: i64) -> Money {
        money(amount_minor, "KRW")
    }

    fn share<'a>(account: &'a Account, amount: &'a Money) -> Share<'a> {
        Share { account, amount }
    }

    #[track_caller]
    fn check(entry: Result<Entry, RuleError>, event_type: &str, expected: &[(&Account, i64)]) {
        let entry = entry.expect(event_type);
        assert_eq!(entry.event_type(), event_type);
        let actual: Vec<(Uuid, i64, &str)> = entry
            .postings()
            .iter()
            .map(|p| (p.account_id, p.amount_minor, p.currency.as_str()))
            .collect();
        let expected: Vec<(Uuid, i64, &str)> = expected
            .iter()
            .map(|(a, x)| (a.id, *x, a.currency.as_str()))
            .collect();
        assert_eq!(actual, expected, "{event_type}");
    }

    struct Book {
        bank: Account,
        bank2: Account,
        card: Account,
        loan: Account,
        deposit: Account,
        friend: Account,
        friend2: Account,
        friend3: Account,
        owed: Account,
        food: Account,
        fees: Account,
        salary: Account,
        opening: Account,
        adjust: Account,
        fx: Account,
        cny: Account,
        fx_cny: Account,
        fees_cny: Account,
        cash: Account,
        wallet: Account,
        other: Account,
    }

    fn book() -> Book {
        use Kind::*;
        Book {
            bank: acct(1, Bank, "KRW"),
            bank2: acct(2, Bank, "KRW"),
            card: acct(3, CreditCard, "KRW"),
            loan: acct(4, Loan, "KRW"),
            deposit: acct(5, Deposit, "KRW"),
            friend: acct(6, Receivable, "KRW"),
            friend2: acct(7, Receivable, "KRW"),
            friend3: acct(8, Receivable, "KRW"),
            owed: acct(9, Payable, "KRW"),
            food: acct(10, Expense, "KRW"),
            fees: acct(11, Expense, "KRW"),
            salary: acct(12, Income, "KRW"),
            opening: acct(13, Equity, "KRW"),
            adjust: acct(14, Equity, "KRW"),
            fx: acct(15, Equity, "KRW"),
            cny: acct(16, Bank, "CNY"),
            fx_cny: acct(17, Equity, "CNY"),
            fees_cny: acct(18, Expense, "CNY"),
            cash: acct(20, Cash, "KRW"),
            wallet: acct(21, Wallet, "KRW"),
            other: acct(22, OtherAsset, "KRW"),
        }
    }

    #[test]
    fn postings_match_design_7_3() {
        let b = &book();
        let (x, y) = (&krw(9_500), &krw(100_000));

        check(
            expense(&b.bank, &b.food, x),
            "expense",
            &[(&b.food, 9_500), (&b.bank, -9_500)],
        );
        check(
            expense(&b.card, &b.food, x),
            "expense",
            &[(&b.food, 9_500), (&b.card, -9_500)],
        );
        // A friend paid for me, and a friend who will not pay me back.
        check(
            expense(&b.owed, &b.food, x),
            "expense",
            &[(&b.food, 9_500), (&b.owed, -9_500)],
        );
        check(
            expense(&b.friend, &b.food, x),
            "expense",
            &[(&b.food, 9_500), (&b.friend, -9_500)],
        );
        check(
            card_payment(&b.card, &b.bank, x),
            "card_payment",
            &[(&b.card, 9_500), (&b.bank, -9_500)],
        );
        check(
            card_fee(&b.card, &b.fees, &krw(1_200)),
            "card_fee",
            &[(&b.fees, 1_200), (&b.card, -1_200)],
        );
        check(
            transfer(&b.bank, &b.bank2, y, None),
            "transfer",
            &[(&b.bank2, 100_000), (&b.bank, -100_000)],
        );
        check(
            transfer(&b.bank, &b.bank2, y, Some(share(&b.fees, &krw(500)))),
            "transfer",
            &[
                (&b.bank2, 100_000),
                (&b.bank, -100_000),
                (&b.fees, 500),
                (&b.bank, -500),
            ],
        );
        check(
            lend(&b.bank, &b.friend, y),
            "lend",
            &[(&b.friend, 100_000), (&b.bank, -100_000)],
        );
        check(
            collect(&b.bank, &b.friend, &krw(40_000)),
            "collect",
            &[(&b.bank, 40_000), (&b.friend, -40_000)],
        );
        check(
            borrow(&b.bank, &b.owed, &krw(200_000)),
            "borrow",
            &[(&b.bank, 200_000), (&b.owed, -200_000)],
        );
        check(
            repay(&b.bank, &b.owed, y, None),
            "repay",
            &[(&b.owed, 100_000), (&b.bank, -100_000)],
        );
        check(
            repay(&b.bank, &b.loan, y, Some(share(&b.fees, &krw(3_000)))),
            "repay",
            &[(&b.loan, 100_000), (&b.bank, -103_000), (&b.fees, 3_000)],
        );
        check(
            shared_expense(
                &b.bank,
                &b.food,
                &krw(60_000),
                &[share(&b.friend, &krw(30_000))],
            ),
            "shared_expense",
            &[(&b.food, 30_000), (&b.friend, 30_000), (&b.bank, -60_000)],
        );
        check(
            pay_for(&b.bank, &b.friend, &krw(30_000)),
            "pay_for",
            &[(&b.friend, 30_000), (&b.bank, -30_000)],
        );
        check(
            income(&b.bank, &b.salary, &krw(1_500_000)),
            "income",
            &[(&b.bank, 1_500_000), (&b.salary, -1_500_000)],
        );
        check(
            refund(&b.bank, Some(&b.food), x, &[]),
            "refund",
            &[(&b.bank, 9_500), (&b.food, -9_500)],
        );
        check(
            refund(&b.card, Some(&b.food), x, &[]),
            "refund",
            &[(&b.card, 9_500), (&b.food, -9_500)],
        );
        check(
            refund(
                &b.bank,
                Some(&b.food),
                &krw(20_000),
                &[share(&b.friend, &krw(5_000))],
            ),
            "refund",
            &[(&b.bank, 20_000), (&b.food, -15_000), (&b.friend, -5_000)],
        );
        check(
            deposit_paid(&b.bank, &b.deposit, y),
            "deposit_paid",
            &[(&b.deposit, 100_000), (&b.bank, -100_000)],
        );
        check(
            deposit_returned(&b.bank, &b.deposit, y),
            "deposit_returned",
            &[(&b.bank, 100_000), (&b.deposit, -100_000)],
        );
        // 1,000.00 CNY -> 190,000 KRW, with a 5.00 CNY fee.
        let (from_amount, to_amount) = (&money(100_000, "CNY"), &krw(190_000));
        let fee = money(500, "CNY");
        check(
            exchange(
                &b.cny,
                from_amount,
                &b.bank,
                to_amount,
                &b.fx_cny,
                &b.fx,
                Some(share(&b.fees_cny, &fee)),
            ),
            "exchange",
            &[
                (&b.bank, 190_000),
                (&b.fx, -190_000),
                (&b.fx_cny, 100_000),
                (&b.cny, -100_000),
                (&b.fees_cny, 500),
                (&b.cny, -500),
            ],
        );
        check(
            opening_balance(&b.bank, &b.opening, y),
            "opening_balance",
            &[(&b.bank, 100_000), (&b.opening, -100_000)],
        );
        check(
            opening_balance(&b.card, &b.opening, &krw(40_000)),
            "opening_balance",
            &[(&b.card, -40_000), (&b.opening, 40_000)],
        );
        check(
            opening_balance(&b.friend, &b.opening, &krw(7_000)),
            "opening_balance",
            &[(&b.friend, 7_000), (&b.opening, -7_000)],
        );
        check(
            opening_balance(&b.owed, &b.opening, &krw(7_000)),
            "opening_balance",
            &[(&b.owed, -7_000), (&b.opening, 7_000)],
        );
        check(
            adjustment(&b.bank, &b.adjust, &krw(-2_000)),
            "adjustment",
            &[(&b.bank, -2_000), (&b.adjust, 2_000)],
        );
        check(
            adjustment(&b.loan, &b.adjust, &krw(-2_000)),
            "adjustment",
            &[(&b.loan, 2_000), (&b.adjust, -2_000)],
        );
    }

    #[test]
    fn accepts_the_other_allowed_accounts() {
        let b = &book();
        let (x, max) = (&krw(10), &krw(MAX_AMOUNT_MINOR));
        check(
            expense(&b.deposit, &b.food, x),
            "expense",
            &[(&b.food, 10), (&b.deposit, -10)],
        );
        check(
            transfer(&b.cash, &b.wallet, x, None),
            "transfer",
            &[(&b.wallet, 10), (&b.cash, -10)],
        );
        check(
            transfer(&b.wallet, &b.other, x, None),
            "transfer",
            &[(&b.other, 10), (&b.wallet, -10)],
        );
        check(
            transfer(&b.other, &b.cash, x, None),
            "transfer",
            &[(&b.cash, 10), (&b.other, -10)],
        );
        check(
            shared_expense(&b.card, &b.food, x, &[share(&b.friend, &krw(4))]),
            "shared_expense",
            &[(&b.food, 6), (&b.friend, 4), (&b.card, -10)],
        );
        check(
            opening_balance(&b.bank, &b.opening, &krw(-10)),
            "opening_balance",
            &[(&b.bank, -10), (&b.opening, 10)],
        );
        check(
            income(&b.bank, &b.salary, max),
            "income",
            &[(&b.bank, MAX_AMOUNT_MINOR), (&b.salary, -MAX_AMOUNT_MINOR)],
        );
    }

    #[test]
    fn shared_expense_with_three_friends() {
        let b = &book();
        let (a, c) = (krw(25_000), krw(20_000));
        check(
            shared_expense(
                &b.bank,
                &b.food,
                &krw(100_000),
                &[
                    share(&b.friend, &a),
                    share(&b.friend2, &a),
                    share(&b.friend3, &c),
                ],
            ),
            "shared_expense",
            &[
                (&b.food, 30_000),
                (&b.friend, 25_000),
                (&b.friend2, 25_000),
                (&b.friend3, 20_000),
                (&b.bank, -100_000),
            ],
        );
    }

    #[test]
    fn refund_of_paid_for_friend_needs_no_category() {
        let b = &book();
        let x = krw(30_000);
        for category in [None, Some(&b.food)] {
            check(
                refund(&b.bank, category, &x, &[share(&b.friend, &x)]),
                "refund",
                &[(&b.bank, 30_000), (&b.friend, -30_000)],
            );
        }
    }

    #[test]
    fn rejects_bad_input() {
        #[track_caller]
        fn err(entry: Result<Entry, RuleError>, field: &'static str, reason: &'static str) {
            assert_eq!(entry.unwrap_err(), RuleError { field, reason });
        }

        let b = &book();
        let ten = &krw(10);
        let zero = &krw(0);
        let negative = &krw(-1);
        let huge = &krw(MAX_AMOUNT_MINOR + 1);
        let min = &krw(i64::MIN);
        let max = &krw(MAX_AMOUNT_MINOR);
        let cny = &money(10, "CNY");
        // 10,000 * 10^15 does not fit in i64.
        let overflow = vec![share(&b.friend, max); 10_000];

        err(expense(&b.bank, &b.food, zero), "amount", "not_positive");
        err(
            expense(&b.bank, &b.food, negative),
            "amount",
            "not_positive",
        );
        err(expense(&b.bank, &b.food, min), "amount", "not_positive");
        err(expense(&b.bank, &b.food, huge), "amount", "too_large");
        err(
            expense(&b.bank, &b.food, cny),
            "amount",
            "currency_mismatch",
        );
        err(expense(&b.cny, &b.food, ten), "amount", "currency_mismatch");
        err(expense(&b.loan, &b.food, ten), "from", "wrong_kind");
        err(expense(&b.bank, &b.salary, ten), "category", "wrong_kind");
        err(income(&b.card, &b.salary, ten), "to", "wrong_kind");
        err(income(&b.bank, &b.food, ten), "source", "wrong_kind");
        err(card_payment(&b.bank2, &b.bank, ten), "card", "wrong_kind");
        err(card_payment(&b.card, &b.card, ten), "from", "wrong_kind");
        err(card_fee(&b.card, &b.salary, ten), "category", "wrong_kind");

        err(transfer(&b.bank, &b.bank, ten, None), "to", "same_account");
        err(
            transfer(&b.bank, &b.cny, ten, None),
            "to",
            "currency_mismatch",
        );
        err(transfer(&b.card, &b.bank, ten, None), "from", "wrong_kind");
        let with_fee = |fee| transfer(&b.bank, &b.bank2, ten, Some(fee));
        err(with_fee(share(&b.fees, zero)), "fee", "not_positive");
        err(with_fee(share(&b.salary, ten)), "fee", "wrong_kind");
        err(
            with_fee(share(&b.fees_cny, cny)),
            "fee",
            "currency_mismatch",
        );

        err(lend(&b.bank, &b.owed, ten), "receivable", "wrong_kind");
        err(collect(&b.card, &b.friend, ten), "to", "wrong_kind");
        err(borrow(&b.bank, &b.card, ten), "debt", "wrong_kind");
        err(repay(&b.bank, &b.friend, ten, None), "debt", "wrong_kind");
        err(
            repay(&b.bank, &b.loan, zero, None),
            "principal",
            "not_positive",
        );
        err(
            repay(&b.bank, &b.loan, ten, Some(share(&b.fees, huge))),
            "interest",
            "too_large",
        );

        let split = |total, others: &[Share]| shared_expense(&b.bank, &b.food, total, others);
        err(split(ten, &[]), "others", "required");
        err(
            split(ten, &[share(&b.friend, ten)]),
            "others",
            "exceeds_total",
        );
        err(split(max, &overflow), "others", "exceeds_total");
        err(split(ten, &[share(&b.owed, ten)]), "others", "wrong_kind");
        err(
            split(ten, &[share(&b.friend, cny)]),
            "others",
            "currency_mismatch",
        );

        err(
            refund(&b.bank, None, ten, &[share(&b.friend, &krw(9))]),
            "category",
            "required",
        );
        err(
            refund(&b.bank, Some(&b.food), ten, &[share(&b.friend, &krw(11))]),
            "others",
            "exceeds_total",
        );
        err(
            refund(&b.bank, Some(&b.food), max, &overflow),
            "others",
            "exceeds_total",
        );
        err(
            deposit_paid(&b.bank, &b.bank2, ten),
            "deposit",
            "wrong_kind",
        );
        err(
            deposit_returned(&b.card, &b.deposit, ten),
            "to",
            "wrong_kind",
        );

        err(
            deposit_paid(&b.deposit, &b.deposit, ten),
            "deposit",
            "same_account",
        );
        err(
            deposit_returned(&b.deposit, &b.deposit, ten),
            "deposit",
            "same_account",
        );
        let all = &[share(&b.friend, ten)];
        err(
            refund(&b.bank, Some(&b.salary), ten, all),
            "category",
            "wrong_kind",
        );
        err(
            refund(&b.bank, Some(&b.fees_cny), ten, all),
            "amount",
            "currency_mismatch",
        );

        err(lend(&b.card, &b.friend, ten), "from", "wrong_kind");
        err(
            shared_expense(&b.loan, &b.food, ten, &[share(&b.friend, &krw(4))]),
            "from",
            "wrong_kind",
        );
        err(repay(&b.card, &b.loan, ten, None), "from", "wrong_kind");
        err(deposit_paid(&b.card, &b.deposit, ten), "from", "wrong_kind");
        err(pay_for(&b.loan, &b.friend, ten), "from", "wrong_kind");
        err(pay_for(&b.owed, &b.friend, ten), "from", "wrong_kind");
        err(
            shared_expense(&b.owed, &b.food, ten, &[share(&b.friend, &krw(4))]),
            "from",
            "wrong_kind",
        );
        err(transfer(&b.bank, &b.card, ten, None), "to", "wrong_kind");
        err(borrow(&b.card, &b.owed, ten), "to", "wrong_kind");
        err(refund(&b.loan, Some(&b.food), ten, &[]), "to", "wrong_kind");
        err(card_fee(&b.bank, &b.fees, ten), "card", "wrong_kind");
        err(collect(&b.bank, &b.owed, ten), "receivable", "wrong_kind");
        err(pay_for(&b.bank, &b.owed, ten), "receivable", "wrong_kind");
        err(
            deposit_returned(&b.bank, &b.bank2, ten),
            "deposit",
            "wrong_kind",
        );
        err(
            shared_expense(&b.bank, &b.salary, ten, all),
            "category",
            "wrong_kind",
        );
        err(
            refund(&b.bank, Some(&b.salary), ten, &[]),
            "category",
            "wrong_kind",
        );
        err(
            refund(&b.bank, Some(&b.fees_cny), ten, &[]),
            "amount",
            "currency_mismatch",
        );
        let cny_friend = acct(19, Kind::Receivable, "CNY");
        let theirs = &[share(&cny_friend, cny)];
        err(split(ten, theirs), "others", "currency_mismatch");
        err(
            refund(&b.bank, Some(&b.food), ten, theirs),
            "others",
            "currency_mismatch",
        );
        err(
            exchange(&b.card, ten, &b.cny, cny, &b.fx, &b.fx_cny, None),
            "from",
            "wrong_kind",
        );
        err(
            exchange(&b.cny, cny, &b.card, ten, &b.fx_cny, &b.fx, None),
            "to",
            "wrong_kind",
        );

        let swap = |from, from_amount, to, to_amount| {
            exchange(from, from_amount, to, to_amount, &b.fx_cny, &b.fx, None)
        };
        err(swap(&b.bank, ten, &b.bank2, ten), "to", "same_currency");
        err(
            swap(&b.cny, ten, &b.bank, ten),
            "from_amount",
            "currency_mismatch",
        );
        err(
            swap(&b.cny, cny, &b.bank, cny),
            "to_amount",
            "currency_mismatch",
        );
        let books = |equity_from, equity_to, fee| {
            exchange(&b.cny, cny, &b.bank, ten, equity_from, equity_to, fee)
        };
        err(books(&b.fees_cny, &b.fx, None), "equity_from", "wrong_kind");
        err(books(&b.fx_cny, &b.food, None), "equity_to", "wrong_kind");
        err(
            books(&b.fx, &b.fx, None),
            "from_amount",
            "currency_mismatch",
        );
        err(
            books(&b.fx_cny, &b.fx_cny, None),
            "to_amount",
            "currency_mismatch",
        );
        err(
            books(&b.fx_cny, &b.fx, Some(share(&b.fees, ten))),
            "fee",
            "currency_mismatch",
        );

        err(
            opening_balance(&b.bank, &b.opening, zero),
            "balance",
            "zero",
        );
        err(
            opening_balance(&b.bank, &b.opening, min),
            "balance",
            "too_large",
        );
        err(
            opening_balance(&b.food, &b.opening, ten),
            "account",
            "wrong_kind",
        );
        err(
            opening_balance(&b.bank, &b.food, ten),
            "equity",
            "wrong_kind",
        );
        err(adjustment(&b.bank, &b.adjust, zero), "amount", "zero");
        err(adjustment(&b.bank, &b.adjust, huge), "amount", "too_large");
        err(
            adjustment(&b.friend, &b.adjust, ten),
            "account",
            "wrong_kind",
        );
        err(
            adjustment(&b.bank, &b.adjust, cny),
            "amount",
            "currency_mismatch",
        );
    }

    #[test]
    fn random_entries_always_balance() {
        let b = &book();
        let mut rng = StdRng::seed_from_u64(73);
        let own = [
            &b.bank, &b.cash, &b.wallet, &b.deposit, &b.other, &b.card, &b.loan,
        ];
        let openable = [&own[..], &[&b.friend, &b.owed]].concat();
        let friends = [&b.friend, &b.friend2, &b.friend3];
        for i in 0..10_000 {
            let amount = rng.random_range(4..=MAX_AMOUNT_MINOR);
            let x = &krw(amount);
            let part = &krw(rng.random_range(1..amount));
            let sign = if rng.random_bool(0.5) { 1 } else { -1 };
            let signed = &krw(sign * amount);
            let cny = &money(rng.random_range(1..=MAX_AMOUNT_MINOR), "CNY");
            let fee = rng.random_bool(0.5).then(|| share(&b.fees, part));
            let cny_fee = rng.random_bool(0.5).then(|| share(&b.fees_cny, cny));
            // One to three friends whose parts sum below the total.
            let count = rng.random_range(1..=3);
            let parts: Vec<Money> = (0..count)
                .map(|_| krw(rng.random_range(1..=(amount - 1) / count)))
                .collect();
            let others: Vec<Share> = friends
                .iter()
                .zip(&parts)
                .map(|(a, x)| share(a, x))
                .collect();
            let opened = openable[rng.random_range(0..openable.len())];
            let adjusted = own[rng.random_range(0..own.len())];
            let entry = match i % 19 {
                0 => income(&b.bank, &b.salary, x),
                1 => expense(&b.card, &b.food, x),
                2 => card_payment(&b.card, &b.bank, x),
                3 => card_fee(&b.card, &b.fees, x),
                4 => transfer(&b.bank, &b.bank2, x, fee),
                5 => lend(&b.bank, &b.friend, x),
                6 => collect(&b.bank, &b.friend, x),
                7 => borrow(&b.bank, &b.owed, x),
                8 => repay(&b.bank, &b.loan, x, fee),
                9 => shared_expense(&b.bank, &b.food, x, &others),
                10 => pay_for(&b.card, &b.friend, x),
                11 => refund(&b.bank, Some(&b.food), x, &others),
                12 => refund(&b.card, Some(&b.food), x, &[]),
                13 => deposit_paid(&b.bank, &b.deposit, x),
                14 => deposit_returned(&b.bank, &b.deposit, x),
                15 => exchange(&b.cny, cny, &b.bank, x, &b.fx_cny, &b.fx, cny_fee),
                16 => opening_balance(opened, &b.opening, signed),
                17 => refund(&b.bank, None, x, &[share(&b.friend, x)]),
                _ => adjustment(adjusted, &b.adjust, signed),
            }
            .unwrap_or_else(|e| panic!("call {i}: {e:?}"));
            for currency in ["KRW", "CNY"] {
                let sum: i64 = entry
                    .postings()
                    .iter()
                    .filter(|p| p.currency == currency)
                    .map(|p| p.amount_minor)
                    .sum();
                assert_eq!(sum, 0, "call {i}");
            }
            assert!(!entry.postings().is_empty(), "call {i}");
            assert!(entry.postings().iter().all(|p| p.amount_minor != 0));
        }
    }

    #[test]
    fn category_tree() {
        for (kind, count) in [(Kind::Expense, 14), (Kind::Income, 6)] {
            let keys: HashSet<&str> = DEFAULT_CATEGORIES
                .iter()
                .filter(|c| c.kind == kind)
                .map(|c| c.key)
                .collect();
            assert_eq!(keys.len(), count);
        }
        assert_eq!(DEFAULT_CATEGORIES.len(), 20);
        for c in DEFAULT_CATEGORIES {
            if let Some(parent) = c.parent {
                let parent = categories::find(c.kind, parent).expect(c.key);
                assert!(parent.parent.is_none(), "{}", c.key);
            }
        }
    }

    #[test]
    fn kinds_round_trip() {
        for s in [
            "bank",
            "cash",
            "wallet",
            "deposit",
            "other_asset",
            "credit_card",
            "loan",
            "receivable",
            "payable",
            "income",
            "expense",
            "equity",
        ] {
            assert_eq!(Kind::parse(s).map(Kind::as_str), Some(s));
        }
        assert_eq!(Kind::parse("asset"), None);
    }
}
