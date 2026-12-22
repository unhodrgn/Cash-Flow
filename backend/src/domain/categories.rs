//! Default categories (design §7.1) and the system equity accounts. Rows are created on first use.

use super::Kind;

pub const OPENING_BALANCE: &str = "opening_balance";
pub const BALANCE_ADJUSTMENT: &str = "balance_adjustment";
pub const FX_TRADING: &str = "fx_trading";

pub struct DefaultCategory {
    pub key: &'static str,
    pub kind: Kind,
    pub parent: Option<&'static str>,
}

const fn expense(key: &'static str, parent: Option<&'static str>) -> DefaultCategory {
    DefaultCategory {
        key,
        kind: Kind::Expense,
        parent,
    }
}

const fn income(key: &'static str) -> DefaultCategory {
    DefaultCategory {
        key,
        kind: Kind::Income,
        parent: None,
    }
}

const LIVING: Option<&str> = Some("living");

pub const DEFAULT_CATEGORIES: &[DefaultCategory] = &[
    expense("rent", None),
    expense("telecom", None),
    expense("transport", None),
    expense("education", None),
    expense("living", None),
    expense("food", LIVING),
    expense("coffee", LIVING),
    expense("household", LIVING),
    expense("entertainment", LIVING),
    expense("clothing", LIVING),
    expense("health_insurance", None),
    expense("medical", None),
    expense("fees_interest", None),
    expense("uncategorised", None),
    income("salary"),
    income("part_time"),
    income("translation"),
    income("interpreting"),
    income("scholarship"),
    income("other"),
];

pub fn find(kind: Kind, key: &str) -> Option<&'static DefaultCategory> {
    DEFAULT_CATEGORIES
        .iter()
        .find(|c| c.kind == kind && c.key == key)
}

/// The app posts to these itself, so they stay as they are and have no children.
pub fn is_system(key: &str) -> bool {
    matches!(key, "uncategorised" | "fees_interest")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PATCH /categories/{key}` names a category by its key alone.
    #[test]
    fn keys_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for c in DEFAULT_CATEGORIES {
            assert!(seen.insert(c.key), "{}", c.key);
        }
    }
}
