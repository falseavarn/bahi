//! Breakdowns and projections over rows from any number of accounts.
//!
//! Money rules:
//! * A row in an excluded category (default "Transfers") is ignored.
//! * A credit with no category, or in "Income", is income.
//! * Every other row is spending. A credit in a spending category (a refund) lowers spending.
//!
//! Projections need `as_of`: the last day the data covers. Pass the last statement date, not
//! today's date, or the current month looks empty.

use crate::{Txn, patterns::Categorizer};
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::{BTreeMap, HashMap};

/// A statement row with its merchant and category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub date: NaiveDate,
    /// Paise. Credit positive, debit negative.
    pub amount: i64,
    pub category: Option<String>,
    pub merchant: Option<String>,
}

pub fn rows(txns: &[Txn], c: &Categorizer) -> Vec<Row> {
    txns.iter()
        .map(|t| {
            let p = c.categorize(&t.narration);
            Row {
                date: t.date,
                amount: t.amount,
                category: p.map(|p| p.category.clone()),
                merchant: p.map(|p| p.merchant.clone()),
            }
        })
        .collect()
}

pub struct Options {
    pub exclude: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            exclude: vec!["Transfers".into()],
        }
    }
}

enum Flow {
    Ignore,
    Income(i64),
    /// Positive for spending, negative for a refund.
    Spend(i64),
}

fn flow(r: &Row, o: &Options) -> Flow {
    match r.category.as_deref() {
        Some(c) if o.exclude.iter().any(|e| e == c) => Flow::Ignore,
        Some("Income") => Flow::Income(r.amount),
        None if r.amount > 0 => Flow::Income(r.amount),
        _ => Flow::Spend(-r.amount),
    }
}

/// Spending in paise if the row counts as spending. A refund is negative.
pub fn spend_of(r: &Row, o: &Options) -> Option<i64> {
    match flow(r, o) {
        Flow::Spend(a) => Some(a),
        _ => None,
    }
}

/// Income in paise if the row counts as income.
pub fn income_of(r: &Row, o: &Options) -> Option<i64> {
    match flow(r, o) {
        Flow::Income(a) => Some(a),
        _ => None,
    }
}

/// True when the row is left out of every total (an excluded category).
pub fn is_ignored(r: &Row, o: &Options) -> bool {
    matches!(flow(r, o), Flow::Ignore)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Day,
    /// Monday to Sunday.
    Week,
    Month,
    Year,
    /// April to March, as used in India.
    FinancialYear,
}

pub fn bucket_start(d: NaiveDate, p: Period) -> NaiveDate {
    let ymd = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
    match p {
        Period::Day => d,
        Period::Week => d - Duration::days(d.weekday().num_days_from_monday() as i64),
        Period::Month => ymd(d.year(), d.month(), 1),
        Period::Year => ymd(d.year(), 1, 1),
        Period::FinancialYear => ymd(
            if d.month() >= 4 {
                d.year()
            } else {
                d.year() - 1
            },
            4,
            1,
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bucket {
    pub start: NaiveDate,
    pub spent: i64,
    pub income: i64,
    pub count: usize,
}

impl Bucket {
    pub fn net(&self) -> i64 {
        self.income - self.spent
    }
}

/// Totals per period, oldest first. Periods with no rows are left out.
pub fn breakdown(rows: &[Row], o: &Options, p: Period) -> Vec<Bucket> {
    let mut m: BTreeMap<NaiveDate, Bucket> = BTreeMap::new();
    for r in rows {
        let start = bucket_start(r.date, p);
        let b = m.entry(start).or_insert_with(|| Bucket {
            start,
            ..Default::default()
        });
        match flow(r, o) {
            Flow::Ignore => continue,
            Flow::Income(a) => b.income += a,
            Flow::Spend(a) => b.spent += a,
        }
        b.count += 1;
    }
    m.into_values().filter(|b| b.count > 0).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Total {
    pub name: String,
    pub spent: i64,
    pub count: usize,
}

fn totals(
    rows: &[Row],
    o: &Options,
    from: NaiveDate,
    to: NaiveDate,
    key: impl Fn(&Row) -> String,
) -> Vec<Total> {
    let mut m: HashMap<String, Total> = HashMap::new();
    for r in rows.iter().filter(|r| r.date >= from && r.date <= to) {
        if let Flow::Spend(a) = flow(r, o) {
            let name = key(r);
            let t = m.entry(name.clone()).or_insert(Total {
                name,
                spent: 0,
                count: 0,
            });
            t.spent += a;
            t.count += 1;
        }
    }
    let mut v: Vec<Total> = m.into_values().collect();
    v.sort_by(|a, b| b.spent.cmp(&a.spent).then(a.name.cmp(&b.name)));
    v
}

/// Spending per category between two dates (both included), largest first.
pub fn by_category(rows: &[Row], o: &Options, from: NaiveDate, to: NaiveDate) -> Vec<Total> {
    totals(rows, o, from, to, |r| {
        r.category.clone().unwrap_or_else(|| "Uncategorized".into())
    })
}

/// Spending per known merchant between two dates, largest first. Rows with no merchant are left out.
pub fn top_merchants(
    rows: &[Row],
    o: &Options,
    from: NaiveDate,
    to: NaiveDate,
    n: usize,
) -> Vec<Total> {
    let known: Vec<Row> = rows
        .iter()
        .filter(|r| r.merchant.is_some())
        .cloned()
        .collect();
    let mut v = totals(&known, o, from, to, |r| r.merchant.clone().unwrap());
    v.truncate(n);
    v
}

fn month_start(d: NaiveDate) -> NaiveDate {
    bucket_start(d, Period::Month)
}

fn next_month(d: NaiveDate) -> NaiveDate {
    let (y, m) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1).unwrap()
}

fn days_in_month(d: NaiveDate) -> i64 {
    (next_month(d) - month_start(d)).num_days()
}

fn month_spent(rows: &[Row], o: &Options, from: NaiveDate, to: NaiveDate) -> i64 {
    by_category(rows, o, from, to).iter().map(|t| t.spent).sum()
}

/// Spending so far this month and the month-end total at the same daily pace.
#[derive(Debug, PartialEq, Eq)]
pub struct MonthPace {
    pub spent_so_far: i64,
    pub projected: i64,
}

pub fn month_pace(rows: &[Row], o: &Options, as_of: NaiveDate) -> MonthPace {
    let spent_so_far = month_spent(rows, o, month_start(as_of), as_of);
    let projected = spent_so_far * days_in_month(as_of) / as_of.day() as i64;
    MonthPace {
        spent_so_far,
        projected,
    }
}

/// Average of the last `n` full months before `as_of`'s month. `None` with no full month.
#[derive(Debug, PartialEq, Eq)]
pub struct Average {
    pub months: usize,
    pub spent: i64,
    pub income: i64,
}

pub fn trailing_average(rows: &[Row], o: &Options, as_of: NaiveDate, n: usize) -> Option<Average> {
    let cur = month_start(as_of);
    let months: Vec<Bucket> = breakdown(rows, o, Period::Month)
        .into_iter()
        .filter(|b| b.start < cur)
        .collect();
    let last: &[Bucket] = &months[months.len().saturating_sub(n)..];
    if last.is_empty() {
        return None;
    }
    let k = last.len() as i64;
    Some(Average {
        months: last.len(),
        spent: last.iter().map(|b| b.spent).sum::<i64>() / k,
        income: last.iter().map(|b| b.income).sum::<i64>() / k,
    })
}

/// Financial-year spending: so far, and projected to 31 March.
/// The rest of this month follows its pace. Later months follow the trailing average.
#[derive(Debug, PartialEq, Eq)]
pub struct YearProjection {
    pub fy_start: NaiveDate,
    pub spent_so_far: i64,
    pub projected: i64,
}

pub fn year_projection(
    rows: &[Row],
    o: &Options,
    as_of: NaiveDate,
    avg_months: usize,
) -> Option<YearProjection> {
    let fy_start = bucket_start(as_of, Period::FinancialYear);
    let avg = trailing_average(rows, o, as_of, avg_months)?;
    let pace = month_pace(rows, o, as_of);
    let fy_end_month = NaiveDate::from_ymd_opt(fy_start.year() + 1, 4, 1).unwrap();
    let mut left = 0;
    let mut m = next_month(as_of);
    while m < fy_end_month {
        left += 1;
        m = next_month(m);
    }
    let spent_so_far = month_spent(rows, o, fy_start, as_of);
    Some(YearProjection {
        fy_start,
        spent_so_far,
        projected: spent_so_far + (pace.projected - pace.spent_so_far) + avg.spent * left,
    })
}

/// Balance at each of the next `months` month starts, if the average monthly net continues.
/// `runway` is the number of months until the balance drops below zero, if it does.
#[derive(Debug, PartialEq, Eq)]
pub struct BalanceProjection {
    pub monthly_net: i64,
    pub balances: Vec<(NaiveDate, i64)>,
    pub runway: Option<usize>,
}

pub fn balance_projection(
    rows: &[Row],
    o: &Options,
    as_of: NaiveDate,
    balance: i64,
    avg_months: usize,
    months: usize,
) -> Option<BalanceProjection> {
    let avg = trailing_average(rows, o, as_of, avg_months)?;
    let monthly_net = avg.income - avg.spent;
    let mut start = month_start(as_of);
    let mut b = balance;
    let mut balances = Vec::new();
    for _ in 0..months {
        start = next_month(start);
        b += monthly_net;
        balances.push((start, b));
    }
    let runway = if monthly_net < 0 && balance >= 0 {
        Some((balance / -monthly_net) as usize)
    } else {
        None
    };
    Some(BalanceProjection {
        monthly_net,
        balances,
        runway,
    })
}

/// A merchant charged about the same amount once a month in each of the last three full months.
#[derive(Debug, PartialEq, Eq)]
pub struct Recurring {
    pub merchant: String,
    /// Median amount, in paise.
    pub amount: i64,
    pub last_date: NaiveDate,
    /// Same day next month.
    pub next_expected: NaiveDate,
}

pub fn recurring(rows: &[Row], o: &Options, as_of: NaiveDate) -> Vec<Recurring> {
    let cur = month_start(as_of);
    let mut wanted = vec![];
    let mut m = cur;
    for _ in 0..3 {
        m = NaiveDate::from_ymd_opt(
            if m.month() == 1 {
                m.year() - 1
            } else {
                m.year()
            },
            if m.month() == 1 { 12 } else { m.month() - 1 },
            1,
        )
        .unwrap();
        wanted.push(m);
    }
    // merchant -> month -> debits (date, amount)
    type Debits = Vec<(NaiveDate, i64)>;
    let mut by: HashMap<&str, HashMap<NaiveDate, Debits>> = HashMap::new();
    for r in rows
        .iter()
        .filter(|r| r.amount < 0 && matches!(flow(r, o), Flow::Spend(_)))
    {
        if let Some(name) = r.merchant.as_deref() {
            by.entry(name)
                .or_default()
                .entry(month_start(r.date))
                .or_default()
                .push((r.date, -r.amount));
        }
    }
    let mut out = vec![];
    for (name, months) in by {
        let per_month: Vec<&Debits> = wanted.iter().filter_map(|m| months.get(m)).collect();
        if per_month.len() != 3 || per_month.iter().any(|v| v.len() != 1) {
            continue;
        }
        let mut amounts: Vec<i64> = per_month.iter().map(|v| v[0].1).collect();
        amounts.sort();
        if amounts[2] * 100 > amounts[0] * 115 {
            continue;
        }
        let last_date = per_month.iter().map(|v| v[0].0).max().unwrap();
        let next = next_month(month_start(last_date));
        let day = last_date.day().min(days_in_month(next) as u32);
        out.push(Recurring {
            merchant: name.to_string(),
            amount: amounts[1],
            last_date,
            next_expected: next.with_day(day).unwrap(),
        });
    }
    out.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.merchant.cmp(&b.merchant)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn row(date: NaiveDate, amount: i64, category: Option<&str>, merchant: Option<&str>) -> Row {
        Row {
            date,
            amount,
            category: category.map(Into::into),
            merchant: merchant.map(Into::into),
        }
    }

    #[test]
    fn bucket_starts() {
        assert_eq!(bucket_start(d(2026, 11, 18), Period::Week), d(2026, 11, 16)); // a Wednesday
        assert_eq!(bucket_start(d(2026, 11, 22), Period::Week), d(2026, 11, 16)); // a Sunday
        assert_eq!(
            bucket_start(d(2026, 3, 31), Period::FinancialYear),
            d(2025, 4, 1)
        );
        assert_eq!(
            bucket_start(d(2026, 4, 1), Period::FinancialYear),
            d(2026, 4, 1)
        );
        assert_eq!(bucket_start(d(2026, 11, 18), Period::Year), d(2026, 1, 1));
    }

    #[test]
    fn money_rules() {
        let rows = vec![
            row(d(2026, 1, 1), -10000, Some("Food"), Some("Swiggy")),
            row(d(2026, 1, 2), 2500, Some("Food"), Some("Swiggy")), // refund
            row(d(2026, 1, 3), -50000, Some("Transfers"), None),    // ignored
            row(d(2026, 1, 4), 900000, None, None),                 // income
            row(d(2026, 1, 5), 100, Some("Income"), None),          // interest
            row(d(2026, 1, 6), -3000, None, None),                  // spending, no category
        ];
        let b = breakdown(&rows, &Options::default(), Period::Month);
        assert_eq!(b.len(), 1);
        assert_eq!(
            (b[0].spent, b[0].income, b[0].count),
            (10000 - 2500 + 3000, 900100, 5)
        );
        assert_eq!(b[0].net(), 900100 - 10500);
    }

    #[test]
    fn breakdown_splits_by_day_and_skips_empty_periods() {
        let rows = vec![
            row(d(2026, 1, 1), -100, None, None),
            row(d(2026, 1, 1), -200, None, None),
            row(d(2026, 1, 9), -50, None, None),
        ];
        let b = breakdown(&rows, &Options::default(), Period::Day);
        assert_eq!(b.iter().map(|x| x.spent).collect::<Vec<_>>(), [300, 50]);
        let only_transfers = vec![row(d(2026, 1, 1), -100, Some("Transfers"), None)];
        assert!(breakdown(&only_transfers, &Options::default(), Period::Month).is_empty());
    }

    #[test]
    fn category_and_merchant_totals() {
        let rows = vec![
            row(d(2026, 1, 1), -300, Some("Food"), Some("Swiggy")),
            row(d(2026, 1, 2), -500, Some("Shopping"), Some("Amazon")),
            row(d(2026, 1, 3), -100, None, None),
            row(d(2026, 2, 1), -999, Some("Food"), Some("Swiggy")), // outside the range
        ];
        let c = by_category(&rows, &Options::default(), d(2026, 1, 1), d(2026, 1, 31));
        assert_eq!(
            c.iter()
                .map(|t| (t.name.as_str(), t.spent))
                .collect::<Vec<_>>(),
            [("Shopping", 500), ("Food", 300), ("Uncategorized", 100)]
        );
        let m = top_merchants(&rows, &Options::default(), d(2026, 1, 1), d(2026, 1, 31), 1);
        assert_eq!((m[0].name.as_str(), m[0].spent), ("Amazon", 500));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn month_pace_projects_month_end() {
        // 10 days in, 1000 spent, 30-day month: 3000.
        let rows = vec![row(d(2026, 11, 3), -1000, None, None)];
        let p = month_pace(&rows, &Options::default(), d(2026, 11, 10));
        assert_eq!((p.spent_so_far, p.projected), (1000, 3000));
    }

    fn three_months() -> Vec<Row> {
        // Aug, Sep, Oct: spend 1000, 2000, 3000. Income 5000 each.
        let mut v = vec![];
        for (m, spend) in [(8, 1000), (9, 2000), (10, 3000)] {
            v.push(row(d(2026, m, 5), -spend, None, None));
            v.push(row(d(2026, m, 1), 5000, None, None));
        }
        v
    }

    #[test]
    fn trailing_average_uses_full_months_only() {
        let mut rows = three_months();
        rows.push(row(d(2026, 11, 2), -99999, None, None)); // current month, left out
        let a = trailing_average(&rows, &Options::default(), d(2026, 11, 10), 3).unwrap();
        assert_eq!((a.months, a.spent, a.income), (3, 2000, 5000));
        let a2 = trailing_average(&rows, &Options::default(), d(2026, 11, 10), 2).unwrap();
        assert_eq!((a2.months, a2.spent), (2, 2500));
        assert!(trailing_average(&rows, &Options::default(), d(2026, 8, 10), 3).is_none());
    }

    #[test]
    fn year_projection_adds_rest_of_month_and_later_months() {
        let rows = three_months();
        // as_of 15 Oct: Oct pace = 3000*31/15 = 6200. Full months before Oct: Aug, Sep: avg 1500.
        // Months after Oct in the FY (Apr 2026 to Mar 2027): Nov to Mar = 5.
        let p = year_projection(&rows, &Options::default(), d(2026, 10, 15), 3).unwrap();
        assert_eq!(p.fy_start, d(2026, 4, 1));
        assert_eq!(p.spent_so_far, 6000);
        assert_eq!(p.projected, 6000 + (6200 - 3000) + 1500 * 5);
    }

    #[test]
    fn balance_projection_and_runway() {
        let rows = three_months(); // avg net = 5000 - 2000 = +3000
        let p =
            balance_projection(&rows, &Options::default(), d(2026, 11, 10), 10000, 3, 3).unwrap();
        assert_eq!(p.monthly_net, 3000);
        assert_eq!(
            p.balances,
            [
                (d(2026, 12, 1), 13000),
                (d(2027, 1, 1), 16000),
                (d(2027, 2, 1), 19000)
            ]
        );
        assert_eq!(p.runway, None);
        let burn = vec![
            row(d(2026, 9, 1), -4000, None, None),
            row(d(2026, 10, 1), -4000, None, None),
        ];
        let p =
            balance_projection(&burn, &Options::default(), d(2026, 11, 10), 10000, 3, 1).unwrap();
        assert_eq!((p.monthly_net, p.runway), (-4000, Some(2)));
    }

    #[test]
    fn finds_monthly_subscription_but_not_varying_or_repeated_spend() {
        let mut rows = vec![];
        for (m, amt) in [(8, 649), (9, 649), (10, 649)] {
            rows.push(row(
                d(2026, m, 12),
                -amt * 100,
                Some("Subscriptions"),
                Some("Netflix"),
            ));
            // Swiggy: two orders a month, different amounts
            rows.push(row(d(2026, m, 3), -30000, Some("Food"), Some("Swiggy")));
            rows.push(row(d(2026, m, 20), -45000, Some("Food"), Some("Swiggy")));
            // Electricity: once a month, amount varies by more than 15%
            rows.push(row(
                d(2026, m, 8),
                -(100000 + (m as i64 - 8) * 40000),
                Some("Bills"),
                Some("Electricity"),
            ));
        }
        let r = recurring(&rows, &Options::default(), d(2026, 11, 10));
        assert_eq!(r.len(), 1);
        assert_eq!(
            (r[0].merchant.as_str(), r[0].amount, r[0].next_expected),
            ("Netflix", 64900, d(2026, 11, 12))
        );
    }

    #[test]
    fn rows_apply_the_categorizer() {
        let t = Txn {
            date: d(2026, 1, 1),
            narration: "UPI-SWIGGY-X".into(),
            reference: String::new(),
            amount: -100,
            balance: 0,
        };
        let r = rows(&[t], &Categorizer::new(&[]).unwrap());
        assert_eq!(r[0].category.as_deref(), Some("Food"));
    }
}
