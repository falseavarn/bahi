//! Text forms of money, dates and account numbers shared by every writer.

use chrono::{Datelike, NaiveDate};

/// "₹1,23,456.78" with Indian digit grouping. A negative amount gets a minus sign.
pub fn inr(paise: i64) -> String {
    let abs = paise.unsigned_abs();
    let digits = (abs / 100).to_string();
    let (head, last3) = digits.split_at(digits.len().saturating_sub(3));
    let mut g = String::new();
    for (i, c) in head.chars().enumerate() {
        if i > 0 && (head.len() - i) % 2 == 0 {
            g.push(',');
        }
        g.push(c);
    }
    if !g.is_empty() {
        g.push(',');
    }
    g.push_str(last3);
    let sign = if paise < 0 { "\u{2212}" } else { "" };
    format!("{sign}\u{20B9}{g}.{:02}", abs % 100)
}

/// "-1234.50": plain decimal rupees for spreadsheets.
pub fn plain(paise: i64) -> String {
    let sign = if paise < 0 { "-" } else { "" };
    let a = paise.unsigned_abs();
    format!("{sign}{}.{:02}", a / 100, a % 100)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// "11 Dec 2026"
pub fn date(d: NaiveDate) -> String {
    format!("{} {} {}", d.day(), MONTHS[d.month0() as usize], d.year())
}

/// "Dec 2026"
pub fn month(d: NaiveDate) -> String {
    format!("{} {}", MONTHS[d.month0() as usize], d.year())
}

/// "XXXX1234": reports can be shared, so only the last four characters show.
pub fn mask(s: &str) -> String {
    let tail: String = s
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("XXXX{tail}")
}

/// "12.3%"
pub fn percent(ratio: f64) -> String {
    format!("{:.1}%", ratio * 100.0)
}

/// Share of income saved. Spending far above income reads "below zero", not "-1223.6%".
pub fn rate(r: Option<f64>) -> String {
    match r {
        None => "none".into(),
        Some(r) if r < -1.0 => "below zero".into(),
        Some(r) => percent(r),
    }
}

pub const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_dates() {
        assert_eq!(inr(12_345_678), "\u{20B9}1,23,456.78");
        assert_eq!(inr(-5), "\u{2212}\u{20B9}0.05");
        assert_eq!(plain(-12_350), "-123.50");
        assert_eq!(plain(5), "0.05");
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(
            (date(d), month(d)),
            ("1 Dec 2026".into(), "Dec 2026".into())
        );
        assert_eq!(mask("50100123456789"), "XXXX6789");
    }
}
