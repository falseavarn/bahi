//! Filters written like the Transactions search box: `-amt:>500 -type:debit`.
//! The search box (in the UI) and the optional filter of a rule share these parts.

use crate::Txn;

/// A value test: equal, greater, less, or inside a range.
#[derive(Debug, PartialEq)]
pub enum Cmp<T> {
    Eq(T),
    Gt(T),
    Ge(T),
    Lt(T),
    Le(T),
    Range(T, T),
}

impl<T: PartialOrd> Cmp<T> {
    pub fn test(&self, v: &T) -> bool {
        match self {
            Cmp::Eq(a) => v == a,
            Cmp::Gt(a) => v > a,
            Cmp::Ge(a) => v >= a,
            Cmp::Lt(a) => v < a,
            Cmp::Le(a) => v <= a,
            Cmp::Range(a, b) => v >= a && v <= b,
        }
    }
}

impl Cmp<String> {
    /// Compare on the first characters of "YYYY-MM-DD", as many as the value has.
    pub fn test_date(&self, date: chrono::NaiveDate) -> bool {
        let d = date.format("%Y-%m-%d").to_string();
        let cut = |v: &String| d[..v.len().min(d.len())].to_string();
        match self {
            Cmp::Eq(v) => d.starts_with(v.as_str()),
            Cmp::Gt(v) => cut(v) > *v,
            Cmp::Ge(v) => cut(v) >= *v,
            Cmp::Lt(v) => cut(v) < *v,
            Cmp::Le(v) => cut(v) <= *v,
            Cmp::Range(a, b) => cut(a) >= *a && cut(b) <= *b,
        }
    }
}

/// `65`, `>65`, `>=65`, `<65`, `<=65` or `65..70`, with `parse` for each value.
pub fn cmp_of<T>(s: &str, parse: impl Fn(&str) -> Option<T>) -> Option<Cmp<T>> {
    if let Some((a, b)) = s.split_once("..") {
        return Some(Cmp::Range(parse(a)?, parse(b)?));
    }
    for (op, make) in [
        (">=", Cmp::Ge as fn(T) -> Cmp<T>),
        ("<=", Cmp::Le),
        (">", Cmp::Gt),
        ("<", Cmp::Lt),
    ] {
        if let Some(rest) = s.strip_prefix(op) {
            return Some(make(parse(rest)?));
        }
    }
    Some(Cmp::Eq(parse(s)?))
}

/// Rupees like "1,000.50" to paise.
pub fn paise(s: &str) -> Option<i64> {
    let s = s.replace(',', "");
    let v: f64 = s.trim().parse().ok()?;
    v.is_finite().then(|| (v * 100.0).round() as i64)
}

/// Split at spaces that are not inside quotes. Returns each word as written.
pub fn words(input: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quoted) = (None, false);
    for (i, c) in input.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        match (c.is_whitespace() && !quoted, start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push(&input[s..i]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(&input[s..]);
    }
    out
}

pub fn unquote(v: &str) -> String {
    v.replace('"', "")
}

/// The part of a rule that is not its pattern: tests on amount, direction, narration and date.
/// An empty filter passes every row.
#[derive(Debug, Default, PartialEq)]
pub struct RuleFilter {
    amt: Vec<Cmp<i64>>,
    narration: Vec<String>,
    date: Vec<Cmp<String>>,
    /// `Some(true)` for debits only, `Some(false)` for credits only.
    debit: Option<bool>,
}

/// The filter names a rule can use, with a hint each.
pub const RULE_PARAMS: [(&str, &str); 4] = [
    ("amt", "amount in rupees: 65, >500, <=100, 100..500"),
    ("type", "debit or credit"),
    ("narration", "text in the narration"),
    ("date", "2026-11, >2026-11-15, 2026-01..2026-03"),
];

impl RuleFilter {
    /// Read the text of a rule filter. An error says what is wrong, for the user.
    pub fn parse(text: &str) -> Result<RuleFilter, String> {
        let mut f = RuleFilter::default();
        for w in words(text) {
            let Some((name, value)) = w.strip_prefix('-').and_then(|r| r.split_once(':')) else {
                return Err(format!(
                    "\"{w}\" is not a filter. Write it like -amt:>500. A rule can use -amt, -type, -narration and -date."
                ));
            };
            let value = unquote(value);
            let bad = || format!("Cannot read the value of -{name}:{value}.");
            match name.to_lowercase().as_str() {
                "amt" | "amount" => f.amt.push(cmp_of(&value, paise).ok_or_else(bad)?),
                "narration" if !value.is_empty() => f.narration.push(value.to_lowercase()),
                "date" => f.date.push(
                    cmp_of(&value, |s| (!s.is_empty()).then(|| s.to_string())).ok_or_else(bad)?,
                ),
                "type" => {
                    f.debit = Some(match value.to_lowercase().chars().next() {
                        Some('d') => true,
                        Some('c') => false,
                        _ => return Err(bad()),
                    })
                }
                "narration" => return Err(bad()),
                other => {
                    return Err(format!(
                        "-{other} is not allowed in a rule. A rule can use -amt, -type, -narration and -date."
                    ));
                }
            }
        }
        Ok(f)
    }

    pub fn matches(&self, t: &Txn) -> bool {
        self.amt.iter().all(|c| c.test(&t.amount.abs()))
            && self
                .narration
                .iter()
                .all(|n| t.narration.to_lowercase().contains(n))
            && self.date.iter().all(|c| c.test_date(t.date))
            && self.debit.is_none_or(|d| (t.amount < 0) == d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn txn(amount: i64, narration: &str) -> Txn {
        Txn {
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            narration: narration.into(),
            reference: String::new(),
            amount,
            balance: 0,
        }
    }

    #[test]
    fn empty_filter_passes_everything() {
        assert!(RuleFilter::parse("  ").unwrap().matches(&txn(-5, "x")));
    }

    #[test]
    fn amount_and_direction_filters() {
        let f = RuleFilter::parse("-amt:>500 -type:debit").unwrap();
        assert!(f.matches(&txn(-60_000, "x")));
        assert!(!f.matches(&txn(-40_000, "x")));
        assert!(!f.matches(&txn(60_000, "x")));
        let f = RuleFilter::parse("-amt:100..200 -date:2026-11 -narration:\"big shop\"").unwrap();
        assert!(f.matches(&txn(-15_000, "Big Shop 12")));
        assert!(!f.matches(&txn(-15_000, "Small shop")));
        assert!(!f.matches(&txn(-25_000, "Big Shop")));
    }

    #[test]
    fn unknown_or_loose_words_are_errors() {
        assert!(RuleFilter::parse("swiggy").is_err());
        assert!(RuleFilter::parse("-tag:work").is_err());
        assert!(RuleFilter::parse("-amt:abc").is_err());
        assert!(RuleFilter::parse("-type:x").is_err());
    }
}
