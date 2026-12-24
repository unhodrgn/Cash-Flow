//! Pure natural-language entry parser and LLM output sanitizer (decision 0010).
//! No I/O, clock, randomness, or floating-point arithmetic.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use time::{Date, Duration, Month};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{Kind, MAX_AMOUNT_MINOR, fx::minor_unit};

const ALLOWED_EVENT_TYPES: [&str; 11] = [
    "expense",
    "income",
    "transfer",
    "shared_expense",
    "pay_for",
    "lend",
    "collect",
    "borrow",
    "repay",
    "card_payment",
    "refund",
];

const MAX_DESCRIPTION_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParseSource {
    Ai,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParseWarning {
    AiUnavailable,
    QuotaReached,
    NoAmountFound,
    AmbiguousCurrencyAccount,
    UnknownAccount,
    UnknownPerson,
    DateInFuture,
    InvalidSplit,
}

#[derive(Debug, Clone)]
pub struct ContextAccount {
    pub id: Uuid,
    pub name: String,
    pub kind: Kind,
    pub currency: String,
}

#[derive(Debug, Clone)]
pub struct ContextCategory {
    pub key: String,
    pub kind: Kind,
    pub label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ContextPerson {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct ParseContext {
    pub today: Date,
    pub base_currency: String,
    pub locale: String,
    pub accounts: Vec<ContextAccount>,
    pub categories: Vec<ContextCategory>,
    pub people: Vec<ContextPerson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ParsedOtherShare {
    pub counterparty_id: Uuid,
    pub amount_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ParsedDraft {
    #[serde(rename = "type")]
    pub event_type: String,
    pub occurred_on: Date,
    pub description: String,
    pub amount_minor: Option<i64>,
    pub currency: String,
    pub account_id: Option<Uuid>,
    pub second_account_id: Option<Uuid>,
    pub category_key: Option<String>,
    pub counterparty_id: Option<Uuid>,
    pub others: Vec<ParsedOtherShare>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ParseResult {
    pub source: ParseSource,
    pub draft: ParsedDraft,
    pub warnings: Vec<ParseWarning>,
}

/// Marks an amount that came as a JSON float, for `parse_llm_amount`.
const JSON_FLOAT_MARK: &str = "float:";

fn deserialize_opt_decimal<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct DecimalVisitor;

    impl<'de> serde::de::Visitor<'de> for DecimalVisitor {
        type Value = Option<String>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a string, number, or null")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D2>(self, d: D2) -> Result<Self::Value, D2::Error>
        where
            D2: serde::Deserializer<'de>,
        {
            d.deserialize_any(self)
        }

        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }

        fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
            Ok(Some(v))
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }

        fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E> {
            Ok(v.is_finite().then(|| format!("{JSON_FLOAT_MARK}{v}")))
        }
    }

    deserializer.deserialize_option(DecimalVisitor)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawLlmOther {
    pub counterparty_id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_decimal")]
    pub amount: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawLlmDraft {
    #[serde(rename = "type")]
    pub event_type: Option<String>,
    pub occurred_on: Option<String>,
    pub description: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_decimal")]
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub account_id: Option<String>,
    pub second_account_id: Option<String>,
    pub category_key: Option<String>,
    pub counterparty_id: Option<String>,
    #[serde(default)]
    pub others: Vec<RawLlmOther>,
}

/// Strictly parses a plain positive decimal string into `i64` minor units without floats.
/// Rejects signs, whitespace, scientific notation, non-zero extra decimal digits, and overflow.
pub fn parse_decimal_minor(raw: &str, currency: &str) -> Option<i64> {
    let units = minor_unit(currency)?;
    let s = raw.trim();
    if s.is_empty() || s.contains(['e', 'E', '+', '-', ' ', '\t', '\n', '\r']) {
        return None;
    }
    let grouped = if units == 0 || s.matches('.').count() > 1 {
        strip_dot_groups(s)
    } else {
        None
    };
    let s = grouped.as_deref().unwrap_or(s);
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => {
            if f.contains('.') || f.is_empty() {
                return None;
            }
            (i, f)
        }
        None => (s, ""),
    };
    if int_part.is_empty() {
        return None;
    }

    let whole_digits = strip_valid_commas(int_part)?;
    if !whole_digits.bytes().all(|b| b.is_ascii_digit())
        || !frac_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }

    let scale_pow = units as usize;
    if frac_part.len() > scale_pow && !frac_part[scale_pow..].bytes().all(|b| b == b'0') {
        return None;
    }

    let whole: i128 = whole_digits.parse().ok()?;
    let scale = 10_i128.pow(units);
    let mut minor = whole.checked_mul(scale)?;
    if scale_pow > 0 && !frac_part.is_empty() {
        let taken = &frac_part[..frac_part.len().min(scale_pow)];
        let mut frac: i128 = taken.parse().ok()?;
        let pad = (scale_pow - taken.len()) as u32;
        frac = frac.checked_mul(10_i128.pow(pad))?;
        minor = minor.checked_add(frac)?;
    }

    if minor <= 0 || minor > i128::from(MAX_AMOUNT_MINOR) {
        return None;
    }
    Some(minor as i64)
}

/// A bare JSON `50.000` arrives as 50, so a float is no amount in a currency without decimals.
fn parse_llm_amount(raw: &str, currency: &str) -> Option<i64> {
    match raw.strip_prefix(JSON_FLOAT_MARK) {
        Some(_) if minor_unit(currency) == Some(0) => None,
        Some(float) => parse_decimal_minor(float, currency),
        None => parse_decimal_minor(raw, currency),
    }
}

fn strip_valid_commas(int_part: &str) -> Option<String> {
    if !int_part.contains(',') {
        return Some(int_part.to_string());
    }
    let groups: Vec<&str> = int_part.split(',').collect();
    if groups[0].is_empty() || groups[0].len() > 3 || !groups[0].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    for g in &groups[1..] {
        if g.len() != 3 || !g.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    Some(groups.concat())
}

/// The digits of a number whose dots all separate thousands (`50.000`, `3.500.000`).
fn strip_dot_groups(s: &str) -> Option<String> {
    if !s.contains('.') || s.contains(',') || s.starts_with('0') {
        return None;
    }
    strip_valid_commas(&s.replace('.', ","))
}

/// Parses a plain positive decimal string into `(whole, frac_digits)` with no floating point.
/// One dot is read as a decimal point: `scaled_to_minor` knows the currency and corrects it.
fn parse_positive_decimal_parts(s: &str) -> Option<(i128, u128, u32)> {
    if s.is_empty() {
        return None;
    }
    let grouped = if s.matches('.').count() > 1 {
        strip_dot_groups(s)
    } else {
        None
    };
    let s = grouped.as_deref().unwrap_or(s);
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => {
            if f.contains('.') || f.is_empty() {
                return None;
            }
            (i, f)
        }
        None => (s, ""),
    };
    let clean_int = strip_valid_commas(int_part)?;
    if clean_int.is_empty()
        || !clean_int.bytes().all(|b| b.is_ascii_digit())
        || !frac_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole: i128 = clean_int.parse().ok()?;
    let frac: u128 = if frac_part.is_empty() {
        0
    } else {
        frac_part.parse().ok()?
    };
    Some((whole, frac, frac_part.len() as u32))
}

/// Scales `(whole, frac, frac_len)` by `multiplier` and shifts into `currency` minor units.
fn scaled_to_minor(
    whole: i128,
    frac: u128,
    frac_len: u32,
    multiplier: i128,
    currency: &str,
) -> Option<i64> {
    let units = minor_unit(currency)?;
    // Without decimals or a multiplier, a dot can only separate thousands: `50.000` is 50000.
    let (whole, frac, frac_len) = if units == 0 && multiplier == 1 && frac_len > 0 {
        if frac_len != 3 || !(1..=999).contains(&whole) {
            return None;
        }
        (whole * 1_000 + i128::try_from(frac).ok()?, 0, 0)
    } else {
        (whole, frac, frac_len)
    };
    let unit_scale = 10_i128.pow(units);
    let total_mult = multiplier.checked_mul(unit_scale)?;
    let mut minor = whole.checked_mul(total_mult)?;
    if frac_len > 0 {
        let denom = 10_i128.checked_pow(frac_len)?;
        let num = i128::try_from(frac).ok()?.checked_mul(total_mult)?;
        if num % denom != 0 {
            return None;
        }
        minor = minor.checked_add(num / denom)?;
    }
    if minor <= 0 || minor > i128::from(MAX_AMOUNT_MINOR) {
        return None;
    }
    Some(minor as i64)
}

fn push_warning(warnings: &mut Vec<ParseWarning>, warning: ParseWarning) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn is_latin_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_cjk_or_hangul(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c as u32,
            0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0x3130..=0x318F
        )
    })
}

/// Finds `needle` (already lowercase) in `haystack` (lowercase), respecting word boundaries
/// for non-CJK terms so `"aa"` does not match inside `"baaz"` and `"minh"` not inside `"thông minh"`.
fn find_term_span(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let cjk = is_cjk_or_hangul(needle);
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let abs = start + rel;
        let end = abs + needle.len();
        if cjk {
            return Some((abs, end));
        }
        let left_ok = haystack[..abs]
            .chars()
            .next_back()
            .is_none_or(|c| !is_latin_word_char(c));
        let right_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_latin_word_char(c));
        if left_ok && right_ok {
            return Some((abs, end));
        }
        start = abs + needle.chars().next()?.len_utf8();
    }
    None
}

fn parse_iso_date(raw: &str) -> Option<Date> {
    let b = raw.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if !b[..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let y: i32 = raw[..4].parse().ok()?;
    let m: u8 = raw[5..7].parse().ok()?;
    let d: u8 = raw[8..10].parse().ok()?;
    Date::from_calendar_date(y, Month::try_from(m).ok()?, d).ok()
}

/// Extracts an ISO date or 4-language relative date keyword, returning `(date, byte_range)`.
fn extract_date(
    text: &str,
    today: Date,
    warnings: &mut Vec<ParseWarning>,
) -> (Date, Option<(usize, usize)>) {
    // 1. Scan ISO YYYY-MM-DD tokens first so dates are never misread as amounts.
    let mut i = 0;
    let bytes = text.as_bytes();
    while i + 10 <= bytes.len() {
        let slice_ok = bytes[i..i + 4].iter().all(u8::is_ascii_digit)
            && bytes[i + 4] == b'-'
            && bytes[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && bytes[i + 7] == b'-'
            && bytes[i + 8..i + 10].iter().all(u8::is_ascii_digit);
        if slice_ok {
            let left_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let right_ok = i + 10 == bytes.len() || !bytes[i + 10].is_ascii_alphanumeric();
            if left_ok
                && right_ok
                && let Ok(s) = std::str::from_utf8(&bytes[i..i + 10])
                && let Some(date) = parse_iso_date(s)
            {
                if date > today {
                    push_warning(warnings, ParseWarning::DateInFuture);
                    return (today, Some((i, i + 10)));
                }
                return (date, Some((i, i + 10)));
            }
        }
        i += 1;
    }

    // 2. Relative date keywords (longest first per language).
    let lower = text.to_lowercase();
    let same_len = lower.len() == text.len();
    let relative: &[(&str, i64)] = &[
        ("hôm kia", 2),
        ("hôm qua", 1),
        ("hôm nay", 0),
        ("yesterday", 1),
        ("today", 0),
        ("그저께", 2),
        ("그제", 2),
        ("어제", 1),
        ("오늘", 0),
        ("前天", 2),
        ("昨天", 1),
        ("今天", 0),
    ];
    for &(phrase, days_ago) in relative {
        if let Some(span) = find_term_span(&lower, phrase) {
            return (today - Duration::days(days_ago), same_len.then_some(span));
        }
    }

    (today, None)
}

#[derive(Debug, Clone)]
struct AmountCandidate {
    /// Byte range in the scanned string to remove from description.
    span: (usize, usize),
    whole: i128,
    frac: u128,
    frac_len: u32,
    multiplier: i128,
    explicit_currency: Option<&'static str>,
    /// Priority: 2 = explicit currency, 1 = scale suffix (k/tr/만/천), 0 = bare number.
    priority: u8,
}

fn parse_currency_code(token: &str) -> Option<&'static str> {
    match token.to_ascii_lowercase().as_str() {
        "krw" | "won" | "원" => Some("KRW"),
        "vnd" | "đồng" | "dong" | "đ" => Some("VND"),
        "cny" | "rmb" | "yuan" | "元" | "块" => Some("CNY"),
        "usd" | "dollar" | "dollars" => Some("USD"),
        _ => None,
    }
}

/// Parses Korean compound amounts like `1만5천원`, `1.5만원`, `5천원`, `9500원`, `1억2천만`.
/// Returns `(value_in_won, had_won_suffix)`.
fn parse_korean_amount(token: &str) -> Option<(i128, u128, u32, i128, bool)> {
    let (body, has_won) = match token.strip_suffix('원') {
        Some(rest) => (rest, true),
        None => (token, false),
    };
    let body = body.strip_prefix('₩').unwrap_or(body);
    let has_won = has_won || token.starts_with('₩');
    if body.is_empty() {
        return None;
    }

    if !body.contains(['억', '만', '천', '백']) {
        let (w, f, fl) = parse_positive_decimal_parts(body)?;
        return has_won.then_some((w, f, fl, 1, true));
    }
    // Reject bare Korean scale words (`만`, `천`, `백`) unless paired with `원`/`₩` or digits.
    if !has_won && !body.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }

    // Compound unit accumulator (integer only).
    let mut total: i128 = 0;
    let mut current = String::new();
    let mut saw_unit = false;
    for ch in body.chars() {
        let mult = match ch {
            '억' => Some(100_000_000_i128),
            '만' => Some(10_000_i128),
            '천' => Some(1_000_i128),
            '백' => Some(100_i128),
            _ => None,
        };
        if let Some(m) = mult {
            saw_unit = true;
            let num_str = if current.is_empty() { "1" } else { &current };
            let (w, f, fl) = parse_positive_decimal_parts(num_str)?;
            let mut part = w.checked_mul(m)?;
            if fl > 0 {
                let denom = 10_i128.checked_pow(fl)?;
                let num = i128::try_from(f).ok()?.checked_mul(m)?;
                if num % denom != 0 {
                    return None;
                }
                part = part.checked_add(num / denom)?;
            }
            total = total.checked_add(part)?;
            current.clear();
        } else if ch.is_ascii_digit() || ch == '.' || ch == ',' {
            current.push(ch);
        } else {
            return None;
        }
    }
    if !saw_unit {
        return None;
    }
    if !current.is_empty() {
        let (w, f, fl) = parse_positive_decimal_parts(&current)?;
        if fl > 0 {
            return None;
        }
        let _ = f;
        total = total.checked_add(w)?;
    }
    (total > 0).then_some((total, 0, 0, 1, has_won))
}

type ParsedToken = (i128, u128, u32, i128, Option<&'static str>, u8);

fn parse_amount_token(token: &str) -> Option<ParsedToken> {
    let trimmed =
        token.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | '(' | ')' | '!' | '?'));
    if trimmed.is_empty() {
        return None;
    }

    // Korean won / compound units (`9500원`, `1만5천원`, `1.5만원`, `₩9500`).
    if trimmed.contains(['원', '₩', '억', '만', '천', '백'])
        && let Some((w, f, fl, m, has_won)) = parse_korean_amount(trimmed)
    {
        return Some((
            w,
            f,
            fl,
            m,
            has_won.then_some("KRW"),
            if has_won { 2 } else { 1 },
        ));
    }

    // Prefix currency symbols: `$4.50`, `¥25`.
    if let Some(rest) = trimmed.strip_prefix('$') {
        let (w, f, fl) = parse_positive_decimal_parts(rest)?;
        return Some((w, f, fl, 1, Some("USD"), 2));
    }
    if let Some(rest) = trimmed
        .strip_prefix('¥')
        .or_else(|| trimmed.strip_prefix('￥'))
    {
        let (w, f, fl) = parse_positive_decimal_parts(rest)?;
        return Some((w, f, fl, 1, Some("CNY"), 2));
    }

    // Suffix currency symbols: `25元`, `25块`, `50000đ`, `50000₫`.
    if let Some(rest) = trimmed
        .strip_suffix('元')
        .or_else(|| trimmed.strip_suffix('块'))
    {
        let (w, f, fl) = parse_positive_decimal_parts(rest)?;
        return Some((w, f, fl, 1, Some("CNY"), 2));
    }
    if let Some(rest) = trimmed
        .strip_suffix('đ')
        .or_else(|| trimmed.strip_suffix('₫'))
    {
        let (w, f, fl) = parse_positive_decimal_parts(rest)?;
        return Some((w, f, fl, 1, Some("VND"), 2));
    }

    let lower = trimmed.to_ascii_lowercase();

    // Vietnamese `1tr5` shorthand (`1_500_000 VND`).
    if let Some((before, after)) = lower.split_once("tr")
        && !before.is_empty()
        && !after.is_empty()
        && before.bytes().all(|b| b.is_ascii_digit() || b == b',')
        && after.bytes().all(|b| b.is_ascii_digit())
    {
        let (w, _, _) = parse_positive_decimal_parts(before)?;
        let f: u128 = after.parse().ok()?;
        let fl = after.len() as u32;
        return Some((w, f, fl, 1_000_000, Some("VND"), 2));
    }

    // Trailing known currency codes glued directly (`9500krw`, `65kvnd`, `25cny`, `12.50usd`).
    for (suffix, cur) in [
        ("krw", "KRW"),
        ("vnd", "VND"),
        ("cny", "CNY"),
        ("rmb", "CNY"),
        ("usd", "USD"),
    ] {
        if let Some(rest) = lower.strip_suffix(suffix)
            && !rest.is_empty()
        {
            if let Some(num) = rest.strip_suffix('k') {
                let (w, f, fl) = parse_positive_decimal_parts(num)?;
                return Some((w, f, fl, 1_000, Some(cur), 2));
            }
            if let Some(num) = rest.strip_suffix("tr") {
                let (w, f, fl) = parse_positive_decimal_parts(num)?;
                return Some((w, f, fl, 1_000_000, Some(cur), 2));
            }
            let (w, f, fl) = parse_positive_decimal_parts(rest)?;
            return Some((w, f, fl, 1, Some(cur), 2));
        }
    }

    // Shorthand scale suffixes: `5.5tr` / `1,5tr` (Vietnamese), `35k` (ambiguous currency).
    if let Some(rest) = lower.strip_suffix("tr") {
        // Accept Vietnamese decimal comma `1,5tr` as well as dot `5.5tr`.
        let normalized = rest.replace(',', ".");
        let (w, f, fl) = parse_positive_decimal_parts(&normalized)?;
        return Some((w, f, fl, 1_000_000, Some("VND"), 2));
    }
    if let Some(rest) = lower.strip_suffix('k') {
        let normalized =
            if rest.contains(',') && rest.split(',').nth(1).is_some_and(|p| p.len() != 3) {
                rest.replace(',', ".")
            } else {
                rest.to_string()
            };
        let (w, f, fl) = parse_positive_decimal_parts(&normalized)?;
        return Some((w, f, fl, 1_000, None, 1));
    }

    // Bare number only (reject tokens like `GS25`, `7-Eleven`, `B12`).
    if trimmed
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
    {
        let (w, f, fl) = parse_positive_decimal_parts(trimmed)?;
        return Some((w, f, fl, 1, None, 0));
    }

    None
}

fn tokenize_with_spans(text: &str) -> Vec<(&str, usize, usize)> {
    let mut out = Vec::new();
    let mut in_tok = false;
    let mut start = 0;
    for (idx, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if in_tok {
                out.push((&text[start..idx], start, idx));
                in_tok = false;
            }
        } else if !in_tok {
            start = idx;
            in_tok = true;
        }
    }
    if in_tok {
        out.push((&text[start..], start, text.len()));
    }
    out
}

fn extract_amount(text: &str) -> Option<AmountCandidate> {
    let tokens = tokenize_with_spans(text);
    let mut best: Option<AmountCandidate> = None;
    let mut idx = 0;
    while idx < tokens.len() {
        let (tok, start, end) = tokens[idx];
        if let Some((whole, frac, frac_len, mut mult, mut exp_cur, mut prio)) =
            parse_amount_token(tok)
        {
            let mut span_end = end;
            // Combine trailing unit/currency word: `65k VND`, `50 nghìn`, `50 triệu`, `15 USD`.
            if let Some(&(next_tok, _, next_end)) = tokens.get(idx + 1) {
                let clean_next = next_tok
                    .trim_matches(|c: char| {
                        matches!(c, ',' | '.' | ';' | ':' | '(' | ')' | '!' | '?')
                    })
                    .to_lowercase();
                if let Some(cur) = parse_currency_code(&clean_next) {
                    if exp_cur.is_none() || exp_cur == Some(cur) {
                        exp_cur = Some(cur);
                        prio = 2;
                        span_end = next_end;
                        idx += 1;
                    }
                } else if mult == 1 && exp_cur.is_none() {
                    match clean_next.as_str() {
                        "nghìn" | "ngàn" | "nghin" | "ngan" => {
                            mult = 1_000;
                            exp_cur = Some("VND");
                            prio = 2;
                            span_end = next_end;
                            idx += 1;
                        }
                        "triệu" | "trieu" => {
                            mult = 1_000_000;
                            exp_cur = Some("VND");
                            prio = 2;
                            span_end = next_end;
                            idx += 1;
                        }
                        _ => {}
                    }
                }
            }

            let cand = AmountCandidate {
                span: (start, span_end),
                whole,
                frac,
                frac_len,
                multiplier: mult,
                explicit_currency: exp_cur,
                priority: prio,
            };
            // Prefer higher priority (explicit currency > scale suffix > bare number); tie-break last.
            if best.as_ref().is_none_or(|b| cand.priority >= b.priority) {
                best = Some(cand);
            }
        }
        idx += 1;
    }
    best
}

fn is_account_compatible(event_type: &str, kind: Kind) -> bool {
    match event_type {
        "expense" | "shared_expense" | "pay_for" | "refund" => {
            matches!(
                kind,
                Kind::Bank | Kind::Cash | Kind::Wallet | Kind::CreditCard
            )
        }
        "card_payment" => matches!(kind, Kind::Bank | Kind::Cash | Kind::Wallet),
        _ => matches!(kind, Kind::Bank | Kind::Cash | Kind::Wallet),
    }
}

fn resolve_currency_and_account(
    event_type: &str,
    explicit_currency: Option<&str>,
    matched_account: Option<&ContextAccount>,
    ctx: &ParseContext,
    warnings: &mut Vec<ParseWarning>,
) -> (String, Option<Uuid>) {
    if let Some(cur) = explicit_currency {
        if let Some(acc) = matched_account
            && acc.currency == cur
            && is_account_compatible(event_type, acc.kind)
        {
            return (cur.to_string(), Some(acc.id));
        }
        let candidates: Vec<&ContextAccount> = ctx
            .accounts
            .iter()
            .filter(|a| a.currency == cur && is_account_compatible(event_type, a.kind))
            .collect();
        if candidates.len() == 1 {
            return (cur.to_string(), Some(candidates[0].id));
        }
        push_warning(warnings, ParseWarning::AmbiguousCurrencyAccount);
        return (cur.to_string(), None);
    }

    if let Some(acc) = matched_account
        && is_account_compatible(event_type, acc.kind)
    {
        return (acc.currency.clone(), Some(acc.id));
    }
    (ctx.base_currency.clone(), None)
}

fn is_second_account_compatible(event_type: &str, kind: Kind) -> bool {
    match event_type {
        "card_payment" => kind == Kind::CreditCard,
        "transfer" => matches!(kind, Kind::Bank | Kind::Cash | Kind::Wallet),
        _ => false,
    }
}

fn match_account_in_text<'a>(
    lower_text: &str,
    accounts: &'a [ContextAccount],
) -> Vec<&'a ContextAccount> {
    let mut sorted: Vec<&ContextAccount> = accounts.iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.name.len()));
    let mut used_spans: Vec<(usize, usize)> = Vec::new();
    let mut found: Vec<(usize, &'a ContextAccount)> = Vec::new();
    for acc in sorted {
        let needle = acc.name.trim().to_lowercase();
        if !needle.is_empty()
            && !found.iter().any(|(_, f)| f.id == acc.id)
            && let Some(span) = find_term_span(lower_text, &needle)
            && !used_spans.iter().any(|&(s, e)| span.0 < e && s < span.1)
        {
            used_spans.push(span);
            found.push((span.0, acc));
        }
    }
    found.sort_by_key(|(pos, _)| *pos);
    found.into_iter().map(|(_, acc)| acc).collect()
}

fn match_person_in_text<'a>(
    lower_text: &str,
    people: &'a [ContextPerson],
) -> Option<&'a ContextPerson> {
    let mut sorted: Vec<&ContextPerson> = people.iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.name.len()));
    for person in sorted {
        let needle = person.name.trim().to_lowercase();
        if !needle.is_empty() && find_term_span(lower_text, &needle).is_some() {
            return Some(person);
        }
    }
    None
}

fn match_category(lower_text: &str, kind: Kind, categories: &[ContextCategory]) -> Option<String> {
    // 1. User custom category labels first (longest match wins).
    let mut labeled: Vec<&ContextCategory> = categories
        .iter()
        .filter(|c| c.kind == kind && c.key != "uncategorised" && c.label.is_some())
        .collect();
    labeled.sort_by(|a, b| {
        b.label
            .as_deref()
            .unwrap_or("")
            .len()
            .cmp(&a.label.as_deref().unwrap_or("").len())
    });
    for cat in labeled {
        if let Some(label) = &cat.label {
            let needle = label.trim().to_lowercase();
            if !needle.is_empty() && find_term_span(lower_text, &needle).is_some() {
                return Some(cat.key.clone());
            }
        }
    }

    // 2. Compact 4-language built-in keyword map (only keys present in `ctx.categories`).
    let keywords: &[(&str, Kind, &[&str])] = &[
        (
            "coffee",
            Kind::Expense,
            &[
                "cà phê",
                "ca phe",
                "cafe",
                "coffee",
                "커피",
                "카페",
                "咖啡",
                "trà sữa",
                "밀크티",
                "奶茶",
            ],
        ),
        (
            "food",
            Kind::Expense,
            &[
                "ăn trưa",
                "ăn tối",
                "ăn sáng",
                "phở",
                "bún",
                "cơm",
                "nướng",
                "lunch",
                "dinner",
                "breakfast",
                "food",
                "meal",
                "점심",
                "저녁",
                "아침",
                "밥",
                "식사",
                "午饭",
                "晚饭",
                "早饭",
                "吃饭",
            ],
        ),
        (
            "transport",
            Kind::Expense,
            &[
                "taxi",
                "grab",
                "uber",
                "xe buýt",
                "metro",
                "subway",
                "bus",
                "택시",
                "지하철",
                "버스",
                "교통",
                "地铁",
                "公交",
                "打车",
            ],
        ),
        (
            "rent",
            Kind::Expense,
            &[
                "tiền nhà",
                "nhà trọ",
                "thuê nhà",
                "rent",
                "월세",
                "집세",
                "房租",
            ],
        ),
        (
            "telecom",
            Kind::Expense,
            &[
                "điện thoại",
                "internet",
                "wifi",
                "4g",
                "5g",
                "telecom",
                "phone",
                "통신비",
                "인터넷",
                "폰요금",
                "话费",
                "网费",
            ],
        ),
        (
            "household",
            Kind::Expense,
            &[
                "siêu thị",
                "tạp hóa",
                "mart",
                "grocery",
                "groceries",
                "마트",
                "장보기",
                "생활용품",
                "超市",
                "日用品",
            ],
        ),
        (
            "entertainment",
            Kind::Expense,
            &[
                "xem phim", "phim", "game", "movie", "cinema", "영화", "게임", "电影",
            ],
        ),
        (
            "clothing",
            Kind::Expense,
            &[
                "quần áo",
                "áo",
                "giày",
                "clothes",
                "shoes",
                "옷",
                "신발",
                "의류",
                "衣服",
                "鞋",
            ],
        ),
        (
            "education",
            Kind::Expense,
            &[
                "học phí",
                "sách",
                "tuition",
                "book",
                "course",
                "학비",
                "책",
                "교재",
                "学费",
                "书",
            ],
        ),
        (
            "medical",
            Kind::Expense,
            &[
                "khám bệnh",
                "thuốc",
                "bệnh viện",
                "hospital",
                "pharmacy",
                "medicine",
                "병원",
                "약국",
                "약",
                "医院",
                "药",
            ],
        ),
        (
            "health_insurance",
            Kind::Expense,
            &["bảo hiểm", "insurance", "건강보험", "보험", "医保", "保险"],
        ),
        (
            "salary",
            Kind::Income,
            &["lương", "salary", "월급", "급여", "工资"],
        ),
        (
            "part_time",
            Kind::Income,
            &[
                "làm thêm",
                "part-time",
                "part time",
                "알바",
                "아르바이트",
                "兼职",
            ],
        ),
        (
            "translation",
            Kind::Income,
            &["dịch thuật", "biên dịch", "translation", "번역", "翻译"],
        ),
        (
            "interpreting",
            Kind::Income,
            &["phiên dịch", "interpreting", "통역", "口译"],
        ),
        (
            "scholarship",
            Kind::Income,
            &["học bổng", "scholarship", "장학금", "奖学金"],
        ),
    ];

    for &(key, cat_kind, words) in keywords {
        if cat_kind != kind {
            continue;
        }
        if !categories.iter().any(|c| c.key == key && c.kind == kind) {
            continue;
        }
        if words
            .iter()
            .any(|w| find_term_span(lower_text, w).is_some())
        {
            return Some(key.to_string());
        }
    }

    None
}

fn remove_spans(text: &str, mut spans: Vec<(usize, usize)>) -> String {
    spans.retain(|&(s, e)| s < e && e <= text.len());
    spans.sort_by_key(|&(s, _)| s);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for (s, e) in spans {
        if s >= cursor && text.is_char_boundary(s) && text.is_char_boundary(e) {
            out.push_str(&text[cursor..s]);
            out.push(' ');
            cursor = e;
        }
    }
    if cursor <= text.len() {
        out.push_str(&text[cursor..]);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_any(lower: &str, words: &[&str]) -> Option<(usize, usize)> {
    words.iter().find_map(|w| find_term_span(lower, w))
}

/// Pure rule-based parser used when AI is disabled, quota is exhausted, or the provider fails.
pub fn parse_local(text: &str, ctx: &ParseContext) -> ParseResult {
    let trimmed = text.trim();
    let mut warnings = Vec::new();
    let mut remove: Vec<(usize, usize)> = Vec::new();

    // 1. Extract date first so ISO dates are never scanned as amounts.
    let (occurred_on, date_span) = extract_date(trimmed, ctx.today, &mut warnings);
    let text_without_date = if let Some((s, e)) = date_span {
        let mut buf = trimmed.to_string();
        if buf.is_char_boundary(s) && buf.is_char_boundary(e) {
            buf.replace_range(s..e, &" ".repeat(e - s));
        }
        remove.push((s, e));
        buf
    } else {
        trimmed.to_string()
    };

    // 2. Detect split/pay-for phrases and clear them before scanning amounts (so `chia 2` is not an amount).
    let lower_full = text_without_date.to_lowercase();
    let same_len = lower_full.len() == text_without_date.len();
    let split_span = has_any(
        &lower_full,
        &[
            "chia đôi",
            "chia 2",
            "split equally",
            "split",
            "더치페이",
            "n/2",
            "aa",
        ],
    );
    let pay_for_span = has_any(
        &lower_full,
        &["trả hộ", "mua hộ", "pay for", "대신 결제", "대신", "代付"],
    );
    let transfer_span = has_any(&lower_full, &["chuyển khoản", "transfer", "이체", "转账"]);
    let income_span = has_any(
        &lower_full,
        &[
            "nhận lương",
            "thu nhập",
            "lương",
            "salary",
            "월급",
            "급여",
            "工资",
            "học bổng",
            "장학금",
            "알바",
            "part-time",
        ],
    );

    let mut scan_for_amount = if same_len {
        text_without_date.clone()
    } else {
        lower_full.clone()
    };
    if let Some((s, e)) = split_span
        && scan_for_amount.is_char_boundary(s)
        && scan_for_amount.is_char_boundary(e)
    {
        scan_for_amount.replace_range(s..e, &" ".repeat(e - s));
    }

    let amount_cand = extract_amount(&scan_for_amount);
    if same_len && let Some(ref c) = amount_cand {
        remove.push(c.span);
    }

    // 3. Match accounts and people.
    let lower = trimmed.to_lowercase();
    let matched_accounts = match_account_in_text(&lower, &ctx.accounts);
    let matched_person = match_person_in_text(&lower, &ctx.people);

    // 4. Infer event type.
    let mut event_type = if income_span.is_some() {
        "income"
    } else if transfer_span.is_some() && matched_accounts.len() >= 2 {
        "transfer"
    } else if pay_for_span.is_some() && matched_person.is_some() {
        "pay_for"
    } else if split_span.is_some() && matched_person.is_some() {
        "shared_expense"
    } else {
        "expense"
    };

    let explicit_currency = amount_cand.as_ref().and_then(|c| c.explicit_currency);
    let (currency, account_id) = resolve_currency_and_account(
        event_type,
        explicit_currency,
        matched_accounts.first().copied(),
        ctx,
        &mut warnings,
    );

    let second_account_id = if event_type == "transfer" {
        matched_accounts
            .iter()
            .copied()
            .find(|a| {
                Some(a.id) != account_id
                    && a.currency == currency
                    && matches!(a.kind, Kind::Bank | Kind::Cash | Kind::Wallet)
            })
            .map(|a| a.id)
    } else {
        None
    };
    if event_type == "transfer" && second_account_id.is_none() {
        event_type = "expense";
    }

    let amount_minor = amount_cand
        .and_then(|c| scaled_to_minor(c.whole, c.frac, c.frac_len, c.multiplier, &currency));
    if amount_minor.is_none() {
        push_warning(&mut warnings, ParseWarning::NoAmountFound);
    }

    let mut others = Vec::new();
    let mut counterparty_id = None;
    if event_type == "pay_for" {
        counterparty_id = matched_person.map(|p| p.id);
    } else if event_type == "shared_expense" {
        if let (Some(person), Some(total)) = (matched_person, amount_minor)
            && total >= 2
        {
            others.push(ParsedOtherShare {
                counterparty_id: person.id,
                amount_minor: total / 2,
            });
        } else {
            event_type = "expense";
        }
    }

    let category_key = match event_type {
        "income" => match_category(&lower, Kind::Income, &ctx.categories),
        "expense" | "shared_expense" => match_category(&lower, Kind::Expense, &ctx.categories),
        _ => None,
    };

    let cleaned = remove_spans(trimmed, remove);
    let description = if cleaned.is_empty() {
        truncate_chars(trimmed, MAX_DESCRIPTION_CHARS)
    } else {
        truncate_chars(
            cleaned
                .trim_matches(|c: char| matches!(c, ',' | '-' | ':' | ';'))
                .trim(),
            MAX_DESCRIPTION_CHARS,
        )
    };

    ParseResult {
        source: ParseSource::Local,
        draft: ParsedDraft {
            event_type: event_type.to_string(),
            occurred_on,
            description,
            amount_minor,
            currency,
            account_id,
            second_account_id,
            category_key,
            counterparty_id,
            others,
        },
        warnings,
    }
}

fn resolve_account(raw: &str, accounts: &[ContextAccount]) -> Option<ContextAccount> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(id) = Uuid::parse_str(trimmed) {
        return accounts.iter().find(|a| a.id == id).cloned();
    }
    let lower = trimmed.to_lowercase();
    accounts
        .iter()
        .find(|a| a.name.trim().to_lowercase() == lower)
        .cloned()
}

fn resolve_person(raw: &str, people: &[ContextPerson]) -> Option<ContextPerson> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(id) = Uuid::parse_str(trimmed) {
        return people.iter().find(|p| p.id == id).cloned();
    }
    let lower = trimmed.to_lowercase();
    people
        .iter()
        .find(|p| p.name.trim().to_lowercase() == lower)
        .cloned()
}

/// Validates and sanitizes raw LLM JSON strictly against the user's open ledger entities.
pub fn normalize_llm(raw: RawLlmDraft, fallback_text: &str, ctx: &ParseContext) -> ParseResult {
    let mut warnings = Vec::new();

    let mut event_type = raw
        .event_type
        .as_deref()
        .map(str::trim)
        .filter(|t| ALLOWED_EVENT_TYPES.contains(t))
        .unwrap_or("expense")
        .to_string();

    let occurred_on = match raw
        .occurred_on
        .as_deref()
        .and_then(|s| parse_iso_date(s.trim()))
    {
        Some(d) if d > ctx.today => {
            push_warning(&mut warnings, ParseWarning::DateInFuture);
            ctx.today
        }
        Some(d) => d,
        None => ctx.today,
    };

    let explicit_currency = raw
        .currency
        .as_deref()
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| minor_unit(c).is_some());

    let mut unknown_account = false;
    let matched_account = match raw
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(tok) => match resolve_account(tok, &ctx.accounts) {
            Some(acc) => Some(acc),
            None => {
                unknown_account = true;
                push_warning(&mut warnings, ParseWarning::UnknownAccount);
                None
            }
        },
        None => None,
    };

    let (currency, account_id) = if unknown_account {
        (
            explicit_currency
                .clone()
                .unwrap_or_else(|| ctx.base_currency.clone()),
            None,
        )
    } else {
        resolve_currency_and_account(
            &event_type,
            explicit_currency.as_deref(),
            matched_account.as_ref(),
            ctx,
            &mut warnings,
        )
    };

    let second_account_id = match raw
        .second_account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(tok) if matches!(event_type.as_str(), "transfer" | "card_payment") => {
            match resolve_account(tok, &ctx.accounts) {
                Some(acc)
                    if Some(acc.id) != account_id
                        && acc.currency == currency
                        && is_second_account_compatible(&event_type, acc.kind) =>
                {
                    Some(acc.id)
                }
                Some(_) => None,
                None => {
                    push_warning(&mut warnings, ParseWarning::UnknownAccount);
                    None
                }
            }
        }
        _ => None,
    };

    let mut counterparty_id = match raw
        .counterparty_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(tok) => match resolve_person(tok, &ctx.people) {
            Some(p) => Some(p.id),
            None => {
                push_warning(&mut warnings, ParseWarning::UnknownPerson);
                None
            }
        },
        None => None,
    };

    let amount_minor = raw
        .amount
        .as_deref()
        .and_then(|s| parse_llm_amount(s, &currency));
    if amount_minor.is_none() {
        push_warning(&mut warnings, ParseWarning::NoAmountFound);
    }

    let mut category_key = raw.category_key.as_deref().and_then(|k| {
        let key = k.trim();
        if key.is_empty() || key == "uncategorised" {
            return None;
        }
        let wanted = match event_type.as_str() {
            "income" => Some(Kind::Income),
            "expense" | "shared_expense" | "refund" => Some(Kind::Expense),
            _ => None,
        }?;
        ctx.categories
            .iter()
            .find(|c| c.key == key && c.kind == wanted)
            .map(|c| c.key.clone())
    });

    let mut others = Vec::new();
    if event_type == "shared_expense" && !raw.others.is_empty() {
        let mut seen = HashSet::new();
        let mut valid = true;
        let mut sum: i128 = 0;
        for o in &raw.others {
            let person = o
                .counterparty_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|tok| {
                    let resolved = resolve_person(tok, &ctx.people);
                    if resolved.is_none() {
                        push_warning(&mut warnings, ParseWarning::UnknownPerson);
                    }
                    resolved
                });
            let amt = o
                .amount
                .as_deref()
                .and_then(|s| parse_llm_amount(s, &currency));
            match (person, amt) {
                (Some(p), Some(a)) if seen.insert(p.id) => {
                    sum += i128::from(a);
                    others.push(ParsedOtherShare {
                        counterparty_id: p.id,
                        amount_minor: a,
                    });
                }
                _ => {
                    valid = false;
                }
            }
        }
        if !valid {
            others.clear();
            push_warning(&mut warnings, ParseWarning::InvalidSplit);
        } else if let Some(total) = amount_minor {
            if others.len() == 1 && sum == i128::from(total) {
                event_type = "pay_for".to_string();
                counterparty_id = Some(others[0].counterparty_id);
                others.clear();
                category_key = None;
            } else if sum >= i128::from(total) {
                others.clear();
                push_warning(&mut warnings, ParseWarning::InvalidSplit);
            }
        }
    }

    let description = raw
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_text.trim());

    ParseResult {
        source: ParseSource::Ai,
        draft: ParsedDraft {
            event_type,
            occurred_on,
            description: truncate_chars(description, MAX_DESCRIPTION_CHARS),
            amount_minor,
            currency,
            account_id,
            second_account_id,
            category_key,
            counterparty_id,
            others,
        },
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn ctx() -> ParseContext {
        ParseContext {
            today: date!(2026 - 03 - 10),
            base_currency: "KRW".into(),
            locale: "vi".into(),
            accounts: vec![
                ContextAccount {
                    id: Uuid::from_u128(1),
                    name: "Woori".into(),
                    kind: Kind::Bank,
                    currency: "KRW".into(),
                },
                ContextAccount {
                    id: Uuid::from_u128(2),
                    name: "Shinhan Card".into(),
                    kind: Kind::CreditCard,
                    currency: "KRW".into(),
                },
                ContextAccount {
                    id: Uuid::from_u128(3),
                    name: "Vietcombank".into(),
                    kind: Kind::Bank,
                    currency: "VND".into(),
                },
                ContextAccount {
                    id: Uuid::from_u128(4),
                    name: "Tiền mặt VND".into(),
                    kind: Kind::Cash,
                    currency: "VND".into(),
                },
                ContextAccount {
                    id: Uuid::from_u128(5),
                    name: "Alipay".into(),
                    kind: Kind::Wallet,
                    currency: "CNY".into(),
                },
            ],
            categories: vec![
                ContextCategory {
                    key: "food".into(),
                    kind: Kind::Expense,
                    label: None,
                },
                ContextCategory {
                    key: "coffee".into(),
                    kind: Kind::Expense,
                    label: None,
                },
                ContextCategory {
                    key: "transport".into(),
                    kind: Kind::Expense,
                    label: None,
                },
                ContextCategory {
                    key: "rent".into(),
                    kind: Kind::Expense,
                    label: None,
                },
                ContextCategory {
                    key: "c_pets".into(),
                    kind: Kind::Expense,
                    label: Some("Thú cưng".into()),
                },
                ContextCategory {
                    key: "salary".into(),
                    kind: Kind::Income,
                    label: None,
                },
            ],
            people: vec![
                ContextPerson {
                    id: Uuid::from_u128(10),
                    name: "Minh".into(),
                },
                ContextPerson {
                    id: Uuid::from_u128(11),
                    name: "Lan".into(),
                },
            ],
        }
    }

    #[test]
    fn parse_decimal_minor_handles_currencies_and_rejects_bad_inputs() {
        assert_eq!(parse_decimal_minor("9500", "KRW"), Some(9_500));
        assert_eq!(parse_decimal_minor("9,500", "KRW"), Some(9_500));
        assert_eq!(parse_decimal_minor("9500.00", "KRW"), Some(9_500));
        assert_eq!(parse_decimal_minor("12", "USD"), Some(1_200));
        assert_eq!(parse_decimal_minor("12.5", "USD"), Some(1_250));
        assert_eq!(parse_decimal_minor("12.50", "CNY"), Some(1_250));
        assert_eq!(parse_decimal_minor("1,234.56", "USD"), Some(123_456));
        assert_eq!(
            parse_decimal_minor(&MAX_AMOUNT_MINOR.to_string(), "KRW"),
            Some(MAX_AMOUNT_MINOR)
        );

        for bad in [
            "",
            "0",
            "-100",
            "+100",
            "12.5",
            "1e5",
            "12.345",
            "1,23",
            "abc",
            "1000000000000001",
        ] {
            let cur = if bad == "12.5" { "KRW" } else { "USD" };
            assert_eq!(parse_decimal_minor(bad, cur), None, "{bad} {cur}");
        }
    }

    #[test]
    fn parse_local_supports_four_languages_and_shorthands() {
        let c = ctx();
        let cases = [
            ("ăn trưa 9500", Some(9_500), "KRW", Some("food")),
            ("cà phê 35k", Some(35_000), "KRW", Some("coffee")),
            ("tiền nhà 5.5tr", Some(5_500_000), "VND", Some("rent")),
            ("점심 9500원", Some(9_500), "KRW", Some("food")),
            ("택시 1만5천원", Some(15_000), "KRW", Some("transport")),
            ("coffee $4.50", Some(450), "USD", Some("coffee")),
            ("午饭 25元", Some(2_500), "CNY", Some("food")),
            ("phở 65k VND", Some(65_000), "VND", Some("food")),
        ];
        for (input, amount, currency, category) in cases {
            let res = parse_local(input, &c);
            assert_eq!(res.source, ParseSource::Local, "{input}");
            assert_eq!(res.draft.amount_minor, amount, "{input}");
            assert_eq!(res.draft.currency, currency, "{input}");
            assert_eq!(res.draft.category_key.as_deref(), category, "{input}");
        }
    }

    #[test]
    fn parse_local_reads_dot_groups_as_thousands() {
        let krw = ctx();
        let vnd = ParseContext {
            base_currency: "VND".into(),
            ..ctx()
        };
        let usd = ParseContext {
            base_currency: "USD".into(),
            ..ctx()
        };
        let cases = [
            // No currency written: the default currency decides.
            (&vnd, "ăn phở 50.000", Some(50_000)),
            (&krw, "점심 9.500", Some(9_500)),
            (&usd, "lunch 12.50", Some(1_250)),
            (&usd, "lunch 12.500", Some(1_250)),
            // Written currency.
            (&krw, "ăn phở 50.000đ", Some(50_000)),
            (&krw, "ăn phở 50,000đ", Some(50_000)),
            (&krw, "ăn trưa 50.000 vnd", Some(50_000)),
            (&krw, "ăn trưa 50.000vnd", Some(50_000)),
            (&krw, "tiền nhà 3.500.000đ", Some(3_500_000)),
            (&krw, "lương 1.500.000 VND", Some(1_500_000)),
            (&krw, "점심 9.500원", Some(9_500)),
            (&vnd, "점심 ₩9,500", Some(9_500)),
            (&vnd, "coffee $12.50", Some(1_250)),
            (&vnd, "rent 1.500.000 USD", Some(150_000_000)),
            // Before a multiplier one dot is a decimal point.
            (&vnd, "phở 35k", Some(35_000)),
            (&vnd, "phở 1.5k", Some(1_500)),
            (&vnd, "phở 1.500k", Some(1_500)),
            (&vnd, "tiền nhà 1tr5", Some(1_500_000)),
            (&vnd, "tiền nhà 1.5tr", Some(1_500_000)),
            (&vnd, "tiền nhà 1.250 triệu", Some(1_250_000)),
            (&vnd, "월세 1.250만원", Some(12_500)),
            // Malformed grouping is no amount.
            (&vnd, "ăn phở 50.00đ", None),
            (&vnd, "ăn phở 50.00", None),
            (&vnd, "ăn phở 1.50.000đ", None),
            (&vnd, "ăn phở 1500.000đ", None),
            (&vnd, "ăn phở 0.500đ", None),
            (&vnd, "ăn phở 1,234.000đ", None),
            (&vnd, "ăn phở 1.234,000đ", None),
        ];
        for (c, input, amount) in cases {
            let res = parse_local(input, c);
            assert_eq!(res.draft.amount_minor, amount, "{input}");
            assert_eq!(
                res.warnings.contains(&ParseWarning::NoAmountFound),
                amount.is_none(),
                "{input}"
            );
        }
    }

    #[test]
    fn parse_decimal_minor_reads_dot_groups_as_thousands() {
        for (raw, currency, amount) in [
            ("50.000", "VND", Some(50_000)),
            ("9.500", "KRW", Some(9_500)),
            ("3.500.000", "VND", Some(3_500_000)),
            ("50000", "VND", Some(50_000)),
            ("50000.0", "VND", Some(50_000)),
            ("50000.00", "VND", Some(50_000)),
            ("12.500", "USD", Some(1_250)),
            ("0.500", "VND", None),
            ("50.5", "VND", None),
            ("1.50.000", "VND", None),
        ] {
            assert_eq!(
                parse_decimal_minor(raw, currency),
                amount,
                "{raw} {currency}"
            );
        }
    }

    #[test]
    fn parse_local_handles_dates_and_ignores_merchant_name_numbers() {
        let c = ctx();

        let gs = parse_local("2026-03-10 GS25 4500", &c);
        assert_eq!(gs.draft.occurred_on, date!(2026 - 03 - 10));
        assert_eq!(gs.draft.amount_minor, Some(4_500));
        assert!(gs.draft.description.contains("GS25"));

        let seven = parse_local("hôm qua 7-Eleven 3200", &c);
        assert_eq!(seven.draft.occurred_on, date!(2026 - 03 - 09));
        assert_eq!(seven.draft.amount_minor, Some(3_200));

        let ko = parse_local("어제 점심 12000", &c);
        assert_eq!(ko.draft.occurred_on, date!(2026 - 03 - 09));
        assert_eq!(ko.draft.amount_minor, Some(12_000));

        let en = parse_local("yesterday lunch 15 USD", &c);
        assert_eq!(en.draft.occurred_on, date!(2026 - 03 - 09));
        assert_eq!(en.draft.amount_minor, Some(1_500));
        assert_eq!(en.draft.currency, "USD");

        let zh = parse_local("昨天 地铁 5元", &c);
        assert_eq!(zh.draft.occurred_on, date!(2026 - 03 - 09));
        assert_eq!(zh.draft.amount_minor, Some(500));
        assert_eq!(zh.draft.currency, "CNY");

        let future = parse_local("2099-01-01 lunch 1000", &c);
        assert_eq!(future.draft.occurred_on, c.today);
        assert!(future.warnings.contains(&ParseWarning::DateInFuture));
    }

    #[test]
    fn foreign_currency_disambiguates_or_clears_account() {
        let c = ctx();
        // Two open VND accounts -> clears account and warns.
        let ambiguous = parse_local("phở 65k VND", &c);
        assert_eq!(ambiguous.draft.currency, "VND");
        assert_eq!(ambiguous.draft.account_id, None);
        assert!(
            ambiguous
                .warnings
                .contains(&ParseWarning::AmbiguousCurrencyAccount)
        );

        // Single open CNY wallet -> auto-selects Alipay.
        let unique = parse_local("午饭 25元", &c);
        assert_eq!(unique.draft.currency, "CNY");
        assert_eq!(unique.draft.account_id, Some(Uuid::from_u128(5)));
        assert!(
            !unique
                .warnings
                .contains(&ParseWarning::AmbiguousCurrencyAccount)
        );
    }

    #[test]
    fn matches_custom_entities_splits_and_leaves_unknown_category_empty() {
        let c = ctx();
        let pet = parse_local("thức ăn thú cưng Woori 18000", &c);
        assert_eq!(pet.draft.category_key.as_deref(), Some("c_pets"));
        assert_eq!(pet.draft.account_id, Some(Uuid::from_u128(1)));

        let uncertain = parse_local("đồ lặt vặt 9900", &c);
        assert_eq!(uncertain.draft.category_key, None);
        assert_eq!(uncertain.draft.amount_minor, Some(9_900));

        let shared = parse_local("chia tiền nướng 60k với Minh chia đôi", &c);
        assert_eq!(shared.draft.event_type, "shared_expense");
        assert_eq!(shared.draft.amount_minor, Some(60_000));
        assert_eq!(
            shared.draft.others,
            vec![ParsedOtherShare {
                counterparty_id: Uuid::from_u128(10),
                amount_minor: 30_000,
            }]
        );
    }

    #[test]
    fn normalize_llm_sanitizes_fake_ids_bad_amounts_future_dates_and_splits() {
        let c = ctx();
        let res = normalize_llm(
            RawLlmDraft {
                event_type: Some("drop_table".into()),
                occurred_on: Some("2099-01-01".into()),
                description: Some("Lunch".into()),
                amount: Some("1e5".into()),
                currency: Some("KRW".into()),
                account_id: Some(Uuid::from_u128(999).to_string()),
                second_account_id: None,
                category_key: Some("fake_cat".into()),
                counterparty_id: Some("Ghost".into()),
                others: vec![],
            },
            "Lunch",
            &c,
        );
        assert_eq!(res.source, ParseSource::Ai);
        assert_eq!(res.draft.event_type, "expense");
        assert_eq!(res.draft.occurred_on, c.today);
        assert_eq!(res.draft.amount_minor, None);
        assert_eq!(res.draft.account_id, None);
        assert_eq!(res.draft.category_key, None);
        assert_eq!(res.draft.counterparty_id, None);
        assert!(res.warnings.contains(&ParseWarning::DateInFuture));
        assert!(res.warnings.contains(&ParseWarning::UnknownAccount));
        assert!(res.warnings.contains(&ParseWarning::UnknownPerson));
        assert!(res.warnings.contains(&ParseWarning::NoAmountFound));

        // Single-friend 100% shared_expense converts to pay_for.
        let pay_for = normalize_llm(
            RawLlmDraft {
                event_type: Some("shared_expense".into()),
                occurred_on: Some("2026-03-10".into()),
                description: Some("Coffee for Minh".into()),
                amount: Some("5000".into()),
                currency: Some("KRW".into()),
                account_id: Some(Uuid::from_u128(1).to_string()),
                category_key: Some("coffee".into()),
                others: vec![RawLlmOther {
                    counterparty_id: Some("Minh".into()),
                    amount: Some("5000".into()),
                }],
                ..Default::default()
            },
            "Coffee for Minh",
            &c,
        );
        assert_eq!(pay_for.draft.event_type, "pay_for");
        assert_eq!(pay_for.draft.counterparty_id, Some(Uuid::from_u128(10)));
        assert!(pay_for.draft.others.is_empty());
        assert_eq!(pay_for.draft.category_key, None);

        // Sum of shares >= total with 2 friends clears others and warns InvalidSplit.
        let bad_split = normalize_llm(
            RawLlmDraft {
                event_type: Some("shared_expense".into()),
                occurred_on: Some("2026-03-10".into()),
                description: Some("BBQ".into()),
                amount: Some("50000".into()),
                currency: Some("KRW".into()),
                account_id: Some(Uuid::from_u128(1).to_string()),
                others: vec![
                    RawLlmOther {
                        counterparty_id: Some(Uuid::from_u128(10).to_string()),
                        amount: Some("30000".into()),
                    },
                    RawLlmOther {
                        counterparty_id: Some(Uuid::from_u128(11).to_string()),
                        amount: Some("25000".into()),
                    },
                ],
                ..Default::default()
            },
            "BBQ",
            &c,
        );
        assert!(bad_split.draft.others.is_empty());
        assert!(bad_split.warnings.contains(&ParseWarning::InvalidSplit));
    }

    #[test]
    fn raw_llm_accepts_json_numbers_and_checks_second_account_kind() {
        let mut c = ctx();
        c.accounts.push(ContextAccount {
            id: Uuid::from_u128(6),
            name: "Shinhan Bank".into(),
            kind: Kind::Bank,
            currency: "KRW".into(),
        });

        // Integer & decimal JSON numbers deserialize cleanly and convert without floats.
        let int_raw: RawLlmDraft = serde_json::from_str(
            r#"{"type":"shared_expense","amount":60000,"currency":"KRW","account_id":"1","others":[{"counterparty_id":"Minh","amount":30000}]}"#,
        )
        .unwrap();
        let int_res = normalize_llm(int_raw, "BBQ", &c);
        assert_eq!(int_res.draft.amount_minor, Some(60_000));
        assert_eq!(int_res.draft.others[0].amount_minor, 30_000);

        let dec_raw: RawLlmDraft =
            serde_json::from_str(r#"{"type":"expense","amount":12.5,"currency":"USD"}"#).unwrap();
        let dec_res = normalize_llm(dec_raw, "Coffee", &c);
        assert_eq!(dec_res.draft.amount_minor, Some(1_250));

        // Wrong kind for second_account_id is dropped.
        let bad_card = normalize_llm(
            RawLlmDraft {
                event_type: Some("card_payment".into()),
                amount: Some("50000".into()),
                currency: Some("KRW".into()),
                account_id: Some(Uuid::from_u128(1).to_string()),
                second_account_id: Some(Uuid::from_u128(6).to_string()),
                ..Default::default()
            },
            "pay card",
            &c,
        );
        assert_eq!(bad_card.draft.second_account_id, None);

        let bad_transfer = normalize_llm(
            RawLlmDraft {
                event_type: Some("transfer".into()),
                amount: Some("50000".into()),
                currency: Some("KRW".into()),
                account_id: Some(Uuid::from_u128(1).to_string()),
                second_account_id: Some(Uuid::from_u128(2).to_string()),
                ..Default::default()
            },
            "transfer",
            &c,
        );
        assert_eq!(bad_transfer.draft.second_account_id, None);

        let extra_second = normalize_llm(
            RawLlmDraft {
                event_type: Some("expense".into()),
                amount: Some("1000".into()),
                currency: Some("KRW".into()),
                account_id: Some(Uuid::from_u128(1).to_string()),
                second_account_id: Some(Uuid::from_u128(6).to_string()),
                ..Default::default()
            },
            "snack",
            &c,
        );
        assert_eq!(extra_second.draft.second_account_id, None);
    }

    #[test]
    fn json_float_amount_is_no_amount_without_decimals() {
        let c = ctx();
        for (amount, currency, expected) in [
            // JSON drops the zeros of `50.000`: the thousands are lost, so nothing is guessed.
            ("50.000", "VND", None),
            ("35.123", "VND", None),
            ("9.500", "KRW", None),
            ("50000.0", "VND", None),
            ("50000", "VND", Some(50_000)),
            (r#""50000""#, "VND", Some(50_000)),
            (r#""50.000""#, "VND", Some(50_000)),
            (r#""50000.00""#, "VND", Some(50_000)),
            ("12.5", "USD", Some(1_250)),
            ("12.0", "CNY", Some(1_200)),
            ("12.345", "USD", None),
        ] {
            let raw: RawLlmDraft = serde_json::from_str(&format!(
                r#"{{"type":"expense","amount":{amount},"currency":"{currency}"}}"#
            ))
            .unwrap();
            let res = normalize_llm(raw, "x", &c);
            assert_eq!(res.draft.amount_minor, expected, "{amount} {currency}");
            assert_eq!(
                res.warnings.contains(&ParseWarning::NoAmountFound),
                expected.is_none(),
                "{amount} {currency}"
            );
        }

        let raw: RawLlmDraft = serde_json::from_str(
            r#"{"type":"shared_expense","amount":"60.000","currency":"VND","others":[{"counterparty_id":"Minh","amount":30.000}]}"#,
        )
        .unwrap();
        let res = normalize_llm(raw, "BBQ", &c);
        assert_eq!(res.draft.amount_minor, Some(60_000));
        assert!(res.draft.others.is_empty());
        assert!(res.warnings.contains(&ParseWarning::InvalidSplit));
    }

    #[test]
    fn local_parser_review_regressions() {
        let mut c = ctx();
        c.accounts.push(ContextAccount {
            id: Uuid::from_u128(6),
            name: "Shinhan Bank".into(),
            kind: Kind::Bank,
            currency: "KRW".into(),
        });

        // Transfer preserves appearance order even when destination name is longer than source.
        let tr = parse_local("transfer 100000 Woori to Shinhan Bank", &c);
        assert_eq!(tr.draft.event_type, "transfer");
        assert_eq!(tr.draft.account_id, Some(Uuid::from_u128(1)));
        assert_eq!(tr.draft.second_account_id, Some(Uuid::from_u128(6)));

        // Bare Korean unit does not override the real amount; spaced symbols keep currency.
        assert_eq!(parse_local("만 5000", &c).draft.amount_minor, Some(5_000));
        let manwon = parse_local("만원", &c);
        assert_eq!(manwon.draft.amount_minor, Some(10_000));
        assert_eq!(manwon.draft.currency, "KRW");
        let spaced_ko = parse_local("점심 9500 원", &c);
        assert_eq!(spaced_ko.draft.amount_minor, Some(9_500));
        assert_eq!(spaced_ko.draft.currency, "KRW");
        let spaced_zh = parse_local("午饭 25 元", &c);
        assert_eq!(spaced_zh.draft.amount_minor, Some(2_500));
        assert_eq!(spaced_zh.draft.currency, "CNY");

        // Unicode length-changing lowercase keeps original description intact.
        let uni = parse_local("İstanbul yesterday 5000", &c);
        assert_eq!(uni.draft.occurred_on, date!(2026 - 03 - 09));
        assert_eq!(uni.draft.amount_minor, Some(5_000));
        assert!(
            uni.draft.description.contains("İstanbul"),
            "{}",
            uni.draft.description
        );

        // Trailing matching currency token is stripped from description.
        let rent = parse_local("tiền nhà 1.5tr VND", &c);
        assert_eq!(rent.draft.amount_minor, Some(1_500_000));
        assert_eq!(rent.draft.currency, "VND");
        assert_eq!(rent.draft.description, "tiền nhà");
    }
}
