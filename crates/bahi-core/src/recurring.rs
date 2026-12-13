//! Charges that repeat. They are found from the rows, one series per merchant, and sorted into the
//! groups the user makes, by hand or by auto-sort rules.
//!
//! A row with a merchant is grouped by that merchant. A row that no pattern labels is grouped by
//! a name taken from its narration, so a charge that repeats is found before it has a pattern.

use crate::reports::{Options, Row, spend_of};
use chrono::{Duration, Months, NaiveDate};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cadence {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
}

impl Cadence {
    pub const ALL: [Cadence; 4] = [
        Cadence::Daily,
        Cadence::Weekly,
        Cadence::Monthly,
        Cadence::Quarterly,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cadence::Daily => "Daily",
            Cadence::Weekly => "Weekly",
            Cadence::Monthly => "Monthly",
            Cadence::Quarterly => "Quarterly",
        }
    }

    pub fn parse(s: &str) -> Option<Cadence> {
        Cadence::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(s.trim()))
    }

    /// Payments in a month, times 100.
    fn per_month_x100(self) -> i64 {
        match self {
            Cadence::Daily => 3042,
            Cadence::Weekly => 435,
            Cadence::Monthly => 100,
            Cadence::Quarterly => 33,
        }
    }

    /// The day after `d` that the next payment is due.
    pub fn next_after(self, d: NaiveDate) -> NaiveDate {
        match self {
            Cadence::Daily => d + Duration::days(1),
            Cadence::Weekly => d + Duration::days(7),
            Cadence::Monthly => d.checked_add_months(Months::new(1)).unwrap_or(d),
            Cadence::Quarterly => d.checked_add_months(Months::new(3)).unwrap_or(d),
        }
    }

    /// Days a payment may be late before the series counts as lapsed.
    fn grace(self) -> i64 {
        match self {
            Cadence::Daily => 3,
            Cadence::Weekly => 7,
            Cadence::Monthly => 10,
            Cadence::Quarterly => 20,
        }
    }

    /// Payments a series needs before it counts.
    fn min_count(self) -> usize {
        match self {
            Cadence::Daily => 7,
            Cadence::Weekly => 4,
            Cadence::Monthly | Cadence::Quarterly => 3,
        }
    }

    /// (median gap range, range that 70% of the gaps must fall in), in days.
    fn bands(self) -> ((i64, i64), (i64, i64)) {
        match self {
            Cadence::Daily => ((1, 1), (1, 2)),
            Cadence::Weekly => ((6, 8), (5, 9)),
            Cadence::Monthly => ((27, 33), (25, 37)),
            Cadence::Quarterly => ((84, 98), (78, 105)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// The merchant, or a name taken from the narration when no pattern matched.
    pub merchant: String,
    /// True when a pattern gave the merchant. False when the name comes from the narration.
    pub named: bool,
    pub cadence: Cadence,
    /// Median payment, in paise.
    pub amount: i64,
    pub last: NaiveDate,
    pub next: NaiveDate,
    pub count: usize,
    pub total: i64,
    /// The category most of its payments are in.
    pub category: Option<String>,
    /// False when the next payment is well past due: it may be cancelled.
    pub active: bool,
}

impl Series {
    /// What it costs in an average month, in paise.
    pub fn per_month(&self) -> i64 {
        self.amount * self.cadence.per_month_x100() / 100
    }
}

fn classify(dates: &[NaiveDate]) -> Option<Cadence> {
    let mut gaps: Vec<i64> = dates.windows(2).map(|w| (w[1] - w[0]).num_days()).collect();
    if gaps.is_empty() {
        return None;
    }
    gaps.sort();
    let median = gaps[gaps.len() / 2];
    Cadence::ALL.into_iter().find(|c| {
        let ((lo, hi), (blo, bhi)) = c.bands();
        let inside = gaps.iter().filter(|g| (blo..=bhi).contains(g)).count();
        dates.len() >= c.min_count() && (lo..=hi).contains(&median) && inside * 10 >= gaps.len() * 7
    })
}

/// Words that start many narrations and say how the money moved, not who got it.
const NOISE: [&str; 22] = [
    "UPI", "NEFT", "IMPS", "RTGS", "ACH", "ECS", "NACH", "POS", "ATM", "TXN", "REF", "PAYMENT",
    "PAY", "TO", "FROM", "BY", "DR", "CR", "DEBIT", "AUTOPAY", "MANDATE", "BILL",
];

/// A name for a narration that no pattern matched: its first three words that are letters only,
/// with the transfer words and any word holding a digit left out. `None` if nothing is left.
pub fn narration_name(narration: &str) -> Option<String> {
    // A UPI handle ("@ybl") names the bank, not the payee.
    let mut clean = String::new();
    let mut in_handle = false;
    for c in narration.chars() {
        match (in_handle, c) {
            (_, '@') => in_handle = true,
            (true, c) if c.is_alphanumeric() || c == '.' => {}
            (_, c) => {
                in_handle = false;
                clean.push(c);
            }
        }
    }
    let words: Vec<String> = clean
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && w.chars().all(|c| c.is_alphabetic()))
        .map(|w| w.to_uppercase())
        .filter(|w| !NOISE.contains(&w.as_str()))
        .take(3)
        .collect();
    if words.is_empty() {
        return None;
    }
    // "SPOTIFY SUB" -> "Spotify Sub"
    Some(
        words
            .iter()
            .map(|w| {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_string() + &c.as_str().to_lowercase())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// Whole rupees, or with paise when there are any: "10,000" or "75.50". No grouping, no symbol.
fn rupees(paise: i64) -> String {
    let (r, p) = (paise / 100, paise % 100);
    if p == 0 {
        format!("\u{20B9}{r}")
    } else {
        format!("\u{20B9}{r}.{p:02}")
    }
}

/// The series for one name and its payment days, if the days keep a rhythm.
fn series_of(
    name: &str,
    named: bool,
    days: &BTreeMap<NaiveDate, i64>,
    category: Option<String>,
    as_of: NaiveDate,
) -> Option<Series> {
    let dates: Vec<NaiveDate> = days.keys().copied().collect();
    let cadence = classify(&dates)?;
    let mut amounts: Vec<i64> = days.values().copied().collect();
    amounts.sort();
    let (lo, hi) = (amounts[0], amounts[amounts.len() - 1]);
    // A bill may change from month to month. A daily or weekly charge that swings is just shopping.
    // A transfer (an SIP, money to family) is sent on a rhythm in any amount, so only the rhythm counts.
    let spread = if matches!(cadence, Cadence::Daily | Cadence::Weekly) {
        125
    } else {
        250
    };
    if category.as_deref() != Some("Transfers") && hi * 100 > lo * spread {
        return None;
    }
    let last = dates[dates.len() - 1];
    let next = cadence.next_after(last);
    Some(Series {
        merchant: name.to_string(),
        named,
        cadence,
        amount: amounts[amounts.len() / 2],
        last,
        next,
        count: dates.len(),
        total: amounts.iter().sum(),
        category,
        active: next + Duration::days(cadence.grace()) >= as_of,
    })
}

/// Every series in `rows` (each with its narration), biggest monthly cost first. Debits only;
/// excluded categories are left out.
pub fn detect(rows: &[(Row, String)], o: &Options, as_of: NaiveDate) -> Vec<Series> {
    // name -> day -> (paise spent that day, categories)
    type Days = BTreeMap<NaiveDate, i64>;
    let mut by: HashMap<String, (bool, Days, HashMap<&str, usize>)> = HashMap::new();
    for (r, narration) in rows {
        let Some(a) = spend_of(r, o) else {
            continue;
        };
        let (name, named) = match r.merchant.clone() {
            Some(m) => (m, true),
            None => match narration_name(narration) {
                Some(n) => (n, false),
                None => continue,
            },
        };
        if a <= 0 {
            continue; // a refund
        }
        let e = by.entry(name).or_default();
        e.0 |= named;
        let e = (&mut e.1, &mut e.2);
        *e.0.entry(r.date).or_default() += a;
        if let Some(c) = r.category.as_deref() {
            *e.1.entry(c).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for (merchant, (named, days, cats)) in by {
        let category = cats
            .into_iter()
            .max_by_key(|(c, n)| (*n, *c))
            .map(|(c, _)| c.to_string());
        if let Some(sr) = series_of(&merchant, named, &days, category.clone(), as_of) {
            out.push(sr);
            continue;
        }
        // One name can hold several charges (two SIPs, or a bill and a fee). Try each amount band alone.
        let mut by_amount: Vec<(NaiveDate, i64)> = days.iter().map(|(d, a)| (*d, *a)).collect();
        by_amount.sort_by_key(|x| x.1);
        let mut bands: Vec<Vec<(NaiveDate, i64)>> = Vec::new();
        for x in by_amount {
            match bands.last_mut() {
                Some(b) if x.1 * 100 <= b[b.len() - 1].1 * 125 => b.push(x),
                _ => bands.push(vec![x]),
            }
        }
        if bands.len() < 2 {
            continue;
        }
        for b in bands {
            let typical = b[b.len() / 2].1;
            let label = format!("{merchant} ({})", rupees(typical));
            let band_days: BTreeMap<NaiveDate, i64> = b.into_iter().collect();
            if let Some(sr) = series_of(&label, named, &band_days, category.clone(), as_of) {
                out.push(sr);
            }
        }
    }
    out.sort_by(|a, b| {
        b.per_month()
            .cmp(&a.per_month())
            .then(a.merchant.cmp(&b.merchant))
    });
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleField {
    /// The merchant contains the text.
    Merchant,
    /// The category is the text.
    Category,
    /// The cadence is Daily, Weekly, Monthly or Quarterly.
    Cadence,
    /// A payment of at least this many rupees.
    AmountOver,
}

impl RuleField {
    pub const ALL: [RuleField; 4] = [
        RuleField::Merchant,
        RuleField::Category,
        RuleField::Cadence,
        RuleField::AmountOver,
    ];

    pub fn code(self) -> &'static str {
        match self {
            RuleField::Merchant => "merchant",
            RuleField::Category => "category",
            RuleField::Cadence => "cadence",
            RuleField::AmountOver => "amount",
        }
    }

    pub fn from_code(s: &str) -> Option<RuleField> {
        RuleField::ALL.into_iter().find(|f| f.code() == s)
    }

    /// The words before the value, in a sentence like "Merchant contains netflix".
    pub fn label(self) -> &'static str {
        match self {
            RuleField::Merchant => "Merchant contains",
            RuleField::Category => "Category is",
            RuleField::Cadence => "Repeats",
            RuleField::AmountOver => "Payment is at least (rupees)",
        }
    }
}

/// A rule that puts a series in a group. The first rule that matches wins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub id: i64,
    pub group: String,
    pub field: RuleField,
    pub value: String,
}

/// Rupees like "1,500.50" to paise. `None` for zero, negative or not a number.
pub fn rupees_to_paise(s: &str) -> Option<i64> {
    let v: f64 = s.replace(',', "").trim().parse().ok()?;
    (v.is_finite() && v > 0.0).then(|| (v * 100.0).round() as i64)
}

/// Why a rule's value cannot be used, or `Ok` with the value cleaned.
pub fn check_rule_value(field: RuleField, value: &str) -> Result<String, String> {
    let v = value.trim();
    match field {
        RuleField::Merchant | RuleField::Category if v.is_empty() => {
            Err("Type some text to match.".into())
        }
        RuleField::Cadence => Cadence::parse(v)
            .map(|c| c.name().to_string())
            .ok_or_else(|| "Choose Daily, Weekly, Monthly or Quarterly.".into()),
        RuleField::AmountOver => rupees_to_paise(v)
            .map(|_| v.to_string())
            .ok_or_else(|| "Type an amount in rupees, like 500.".into()),
        _ => Ok(v.to_string()),
    }
}

impl Rule {
    pub fn matches(&self, s: &Series) -> bool {
        match self.field {
            RuleField::Merchant => s
                .merchant
                .to_lowercase()
                .contains(&self.value.to_lowercase()),
            RuleField::Category => s
                .category
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&self.value)),
            RuleField::Cadence => Cadence::parse(&self.value) == Some(s.cadence),
            RuleField::AmountOver => rupees_to_paise(&self.value).is_some_and(|p| s.amount >= p),
        }
    }
}

/// The group of a series: the one picked by hand, else the first matching rule. The flag is true
/// when a rule chose it. `None` means ungrouped.
pub fn group_of(
    s: &Series,
    by_hand: &HashMap<String, String>,
    rules: &[Rule],
) -> Option<(String, bool)> {
    if let Some(g) = by_hand.get(&s.merchant) {
        return Some((g.clone(), false));
    }
    rules
        .iter()
        .find(|r| r.matches(s))
        .map(|r| (r.group.clone(), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn rows(merchant: &str, dates: &[NaiveDate], paise: i64) -> Vec<(Row, String)> {
        dates
            .iter()
            .map(|&date| {
                let r = Row {
                    date,
                    amount: -paise,
                    category: Some("Subscriptions".into()),
                    merchant: Some(merchant.into()),
                };
                (r, String::new())
            })
            .collect()
    }

    fn every(start: NaiveDate, step: i64, n: usize) -> Vec<NaiveDate> {
        (0..n)
            .map(|i| start + Duration::days(step * i as i64))
            .collect()
    }

    #[test]
    fn each_cadence_is_found() {
        let mut all = Vec::new();
        all.extend(rows("Daily Chai", &every(day(2026, 11, 1), 1, 20), 3000));
        all.extend(rows("Weekly Maid", &every(day(2026, 9, 1), 7, 10), 50000));
        let monthly: Vec<_> = (1..=6).map(|m| day(2026, m, 5)).collect();
        all.extend(rows("Netflix", &monthly, 64900));
        let quarterly: Vec<_> = [1, 4, 7, 10]
            .into_iter()
            .map(|m| day(2026, m, 12))
            .collect();
        all.extend(rows("Insurance", &quarterly, 1_200_000));
        let found = detect(&all, &Options::default(), day(2026, 11, 20));
        let c = |m: &str| found.iter().find(|s| s.merchant == m).map(|s| s.cadence);
        assert_eq!(c("Daily Chai"), Some(Cadence::Daily));
        assert_eq!(c("Weekly Maid"), Some(Cadence::Weekly));
        assert_eq!(c("Netflix"), Some(Cadence::Monthly));
        assert_eq!(c("Insurance"), Some(Cadence::Quarterly));
        let ins = found.iter().find(|s| s.merchant == "Insurance").unwrap();
        assert_eq!(ins.next, day(2027, 1, 12));
        assert_eq!(ins.per_month(), 1_200_000 * 33 / 100);
    }

    #[test]
    fn one_off_and_irregular_charges_are_not_series() {
        let mut all = rows("Once", &[day(2026, 3, 1)], 100);
        all.extend(rows(
            "Irregular",
            &[
                day(2026, 1, 1),
                day(2026, 1, 9),
                day(2026, 3, 30),
                day(2026, 4, 2),
            ],
            100,
        ));
        // A weekly charge whose amount swings is shopping, not a subscription.
        let swing: Vec<(Row, String)> = every(day(2026, 9, 1), 7, 8)
            .into_iter()
            .enumerate()
            .map(|(i, date)| {
                (
                    Row {
                        date,
                        amount: -(1000 + 900 * (i as i64 % 2)),
                        category: None,
                        merchant: Some("Grocer".into()),
                    },
                    String::new(),
                )
            })
            .collect();
        all.extend(swing);
        assert!(detect(&all, &Options::default(), day(2026, 11, 1)).is_empty());
    }

    #[test]
    fn a_series_that_stopped_is_marked_lapsed() {
        let dates: Vec<_> = (1..=4).map(|m| day(2026, m, 5)).collect();
        let all = rows("Old Gym", &dates, 100000);
        assert!(detect(&all, &Options::default(), day(2026, 5, 10))[0].active);
        assert!(!detect(&all, &Options::default(), day(2026, 9, 1))[0].active);
    }

    #[test]
    fn a_charge_no_pattern_matches_is_found_by_its_narration() {
        assert_eq!(
            narration_name("UPI-SPOTIFY-SUB-4412@ybl-X9Z"),
            Some("Spotify Sub".into())
        );
        assert_eq!(
            narration_name("ACH D- HDFC LIFE 998877"),
            Some("Hdfc Life".into())
        );
        assert_eq!(narration_name("UPI/123456/789"), None);
        // The reference number changes each month; the name does not.
        let dates: Vec<_> = (1..=5).map(|m| day(2026, m, 9)).collect();
        let all: Vec<(Row, String)> = dates
            .iter()
            .enumerate()
            .map(|(i, &date)| {
                (
                    Row {
                        date,
                        amount: -39900,
                        category: None,
                        merchant: None,
                    },
                    format!("UPI-HOTSTAR-SUB-{}@ybl", 1000 + i),
                )
            })
            .collect();
        let found = detect(&all, &Options::default(), day(2026, 5, 20));
        assert_eq!(found.len(), 1);
        assert_eq!(
            (
                found[0].merchant.as_str(),
                found[0].named,
                found[0].category.clone()
            ),
            ("Hotstar Sub", false, None)
        );
    }

    #[test]
    fn transfers_count_and_may_change_amount() {
        // An SIP and money sent to family: both in "Transfers", the second in a different amount each month.
        let mut all = Vec::new();
        for (i, m) in (1..=6).enumerate() {
            let paise = 500_000 + 300_000 * (i as i64 % 3);
            all.push((
                Row {
                    date: day(2026, m, 7),
                    amount: -paise,
                    category: Some("Transfers".into()),
                    merchant: Some("Mom".into()),
                },
                String::new(),
            ));
        }
        // Not excluded: the screen asks for every category.
        let found = detect(&all, &Options { exclude: vec![] }, day(2026, 6, 20));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].category.as_deref(), Some("Transfers"));
    }

    #[test]
    fn one_name_with_two_charges_is_split_by_amount() {
        // A merchant pattern that also catches an SIP: both repeat monthly, in different amounts.
        let mut all = rows(
            "Bank debit",
            &(1..=6).map(|m| day(2026, m, 12)).collect::<Vec<_>>(),
            184_000,
        );
        all.extend(rows(
            "Bank debit",
            &(1..=6).map(|m| day(2026, m, 10)).collect::<Vec<_>>(),
            1_000_000,
        ));
        let mut found = detect(&all, &Options::default(), day(2026, 6, 20));
        found.sort_by_key(|s| s.amount);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].merchant, "Bank debit (\u{20B9}1840)");
        assert_eq!(found[1].merchant, "Bank debit (\u{20B9}10000)");
    }

    #[test]
    fn a_hand_pick_beats_a_rule_and_the_first_rule_wins() {
        let dates: Vec<_> = (1..=4).map(|m| day(2026, m, 5)).collect();
        let s = detect(
            &rows("Netflix", &dates, 64900),
            &Options::default(),
            day(2026, 5, 1),
        )
        .remove(0);
        let rule = |id, group: &str, field, value: &str| Rule {
            id,
            group: group.into(),
            field,
            value: value.into(),
        };
        let rules = [
            rule(1, "Fun", RuleField::Merchant, "net"),
            rule(2, "Bills", RuleField::Cadence, "monthly"),
        ];
        assert_eq!(
            group_of(&s, &HashMap::new(), &rules),
            Some(("Fun".into(), true))
        );
        let hand = HashMap::from([("Netflix".to_string(), "Bills".to_string())]);
        assert_eq!(group_of(&s, &hand, &rules), Some(("Bills".into(), false)));
        assert_eq!(group_of(&s, &HashMap::new(), &[]), None);
        assert!(rule(3, "Big", RuleField::AmountOver, "500").matches(&s));
        assert!(!rule(3, "Big", RuleField::AmountOver, "5000").matches(&s));
        assert!(check_rule_value(RuleField::Cadence, "Yearly").is_err());
        assert_eq!(
            check_rule_value(RuleField::Cadence, " monthly ").unwrap(),
            "Monthly"
        );
        assert!(check_rule_value(RuleField::AmountOver, "-5").is_err());
    }
}
