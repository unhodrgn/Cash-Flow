//! Money in another currency, only to show it: a booked amount never comes from here.

use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};

use super::{MAX_AMOUNT_MINOR, Money};

/// The currencies in the order of the screens, with their decimals, as in the table `currencies`.
pub const CURRENCIES: [(&str, u32); 4] = [("KRW", 0), ("VND", 0), ("CNY", 2), ("USD", 2)];

fn minor_unit(currency: &str) -> Option<u32> {
    CURRENCIES
        .iter()
        .find(|(code, _)| *code == currency)
        .map(|(_, units)| *units)
}

/// `rate` is `to` per 1 of the amount's currency, both in major units. Rounds half away from zero;
/// `None` if the result is above `MAX_AMOUNT_MINOR`.
pub fn convert(amount: &Money, to: &str, rate: Decimal) -> Option<Money> {
    let major = Decimal::new(amount.amount_minor, minor_unit(&amount.currency)?);
    let amount_minor = major
        .checked_mul(rate)?
        .checked_mul(Decimal::from(10_i64.pow(minor_unit(to)?)))?
        .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
        .to_i64()?;
    (amount_minor.unsigned_abs() <= MAX_AMOUNT_MINOR.unsigned_abs()).then(|| Money {
        amount_minor,
        currency: to.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(amount_minor: i64, from: &str, rate: &str, to: &str, expected: Option<i64>) {
        let amount = Money {
            amount_minor,
            currency: from.into(),
        };
        let expected = expected.map(|amount_minor| Money {
            amount_minor,
            currency: to.into(),
        });
        assert_eq!(convert(&amount, to, rate.parse().unwrap()), expected);
    }

    #[test]
    fn convert_changes_the_minor_unit() {
        check(100_000, "CNY", "190", "KRW", Some(190_000));
        check(
            190_000,
            "KRW",
            "0.0052631578947368421052631579",
            "CNY",
            Some(100_000),
        );
        check(100, "USD", "26071.876599", "VND", Some(26_072));
        check(1_000, "KRW", "19.492344", "VND", Some(19_492));
        check(100, "USD", "6.712404", "CNY", Some(671));
        check(0, "CNY", "190", "KRW", Some(0));
    }

    #[test]
    fn convert_rounds_half_away_from_zero() {
        check(1, "CNY", "50", "KRW", Some(1));
        check(-1, "CNY", "50", "KRW", Some(-1));
        check(1, "CNY", "49.9", "KRW", Some(0));
        check(3, "CNY", "50", "KRW", Some(2));
    }

    #[test]
    fn convert_has_the_largest_amount_of_money() {
        let max = MAX_AMOUNT_MINOR;
        check(max, "KRW", "1", "VND", Some(max));
        check(-max, "KRW", "1", "VND", Some(-max));
        check(max, "KRW", "1.1", "VND", None);
        check(-max, "KRW", "1.1", "VND", None);
        check(max, "USD", "26071.876599", "VND", None);
        check(max, "USD", "79228162514264337593543950335", "VND", None);
    }
}
