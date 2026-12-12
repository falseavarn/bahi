//! Reports for people: PDF, HTML, CSV and a TOML data file.
//!
//! `Report::build` does all the sums once. Each writer only lays out what the report holds, so
//! the four files always agree. The input is already categorized (including moves between the
//! user's own accounts), so a report matches the screens.
//!
//! Reports can be shared, so PDF and HTML show only the last four characters of the customer ID
//! and the account number. The TOML data file is the user's own copy and keeps them in full.

pub mod csv;
pub mod fmt;
pub mod html;
pub mod pdf;

use crate::{
    Txn,
    backup::{AccountData, Backup, PatternData, Summary as DataSummary, TxnData},
    patterns::Pattern,
    reports::{
        self, BalanceProjection, Bucket, MonthPace, Options, Period, Recurring, Row, Total,
        YearProjection,
    },
    store::Account,
};
use chrono::{Datelike, NaiveDate};

/// Every row of every account with its merchant and category, newest first. Rows that no rule
/// claimed (or that a rule called Transfers) are checked for moves between the user's own
/// accounts. The second value counts the rows that matched.
pub fn collect(
    store: &crate::store::Store,
    categorizer: &crate::patterns::Categorizer,
    tag_rules: &crate::tags::TagRules,
) -> Result<(Vec<Tx>, usize), String> {
    use crate::transfers::{Leg, match_own};
    let mut txs = Vec::new();
    let mut manual = store.manual_tags().map_err(|e| e.to_string())?;
    let mut set_cat = store.manual_categories().map_err(|e| e.to_string())?;
    for a in store.accounts().map_err(|e| e.to_string())? {
        for (id, txn) in store.txns_with_ids(a.id).map_err(|e| e.to_string())? {
            let p = categorizer.categorize(&txn.narration);
            txs.push(Tx {
                id,
                tags: manual.remove(&id).unwrap_or_default(),
                auto_tags: tag_rules.tags_for(&txn.narration),
                account_id: a.id,
                merchant: p.map(|p| p.merchant.clone()),
                category: set_cat.remove(&id).or_else(|| p.map(|p| p.category.clone())),
                txn,
            });
        }
    }
    let open: Vec<usize> = (0..txs.len())
        .filter(|&i| txs[i].category.as_deref().is_none_or(|c| c == "Transfers"))
        .collect();
    let legs: Vec<Leg> = open
        .iter()
        .map(|&i| Leg {
            account: txs[i].account_id,
            date: txs[i].txn.date,
            amount: txs[i].txn.amount,
        })
        .collect();
    let mut own_moves = 0;
    for (&i, hit) in open.iter().zip(match_own(&legs)) {
        if hit {
            own_moves += 1;
            txs[i].merchant = Some("Own transfer".into());
            txs[i].category = Some("Transfers".into());
        }
    }
    txs.sort_by_key(|t| std::cmp::Reverse(t.txn.date));
    Ok((txs, own_moves))
}

/// One row with the merchant and category that the rules gave it.
#[derive(Debug, Clone)]
pub struct Tx {
    /// Database id. Tags are kept by it.
    pub id: i64,
    pub account_id: i64,
    pub txn: Txn,
    pub merchant: Option<String>,
    pub category: Option<String>,
    /// Tags added by hand.
    pub tags: Vec<String>,
    /// Tags from tag rules.
    pub auto_tags: Vec<String>,
}

impl Tx {
    /// Hand and rule tags together, sorted, each once.
    pub fn all_tags(&self) -> Vec<String> {
        let mut v: Vec<String> = self.tags.iter().chain(&self.auto_tags).cloned().collect();
        v.sort();
        v.dedup();
        v
    }
}

pub struct Input<'a> {
    pub accounts: &'a [Account],
    pub txs: &'a [Tx],
    /// Every pattern, built-in too.
    pub patterns: &'a [Pattern],
    /// Tags each pattern adds, by pattern id.
    pub pattern_tags: &'a std::collections::HashMap<i64, Vec<String>>,
    pub categories: &'a [String],
    pub tag_rules: &'a [crate::tags::TagRule],
    /// Tag to "#RRGGBB".
    pub tag_colors: &'a std::collections::HashMap<String, String>,
    /// Categories left out of every total. Empty when the user counts transfers.
    pub exclude: Vec<String>,
    /// One account, or all.
    pub account: Option<i64>,
    /// Only rows between these two days (both included).
    pub range: Option<(NaiveDate, NaiveDate)>,
    pub today: NaiveDate,
}

/// Fonts the PDF and HTML writers embed. Both need the rupee sign.
pub struct Fonts<'a> {
    pub regular: &'a [u8],
    pub bold: &'a [u8],
}

#[derive(Debug, Clone)]
pub struct Line {
    pub date: NaiveDate,
    pub account: String,
    pub narration: String,
    pub merchant: Option<String>,
    pub category: Option<String>,
    /// Paise. Spending is positive and a refund is negative. For a full row list: credit positive.
    pub amount: i64,
    pub balance: i64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Figures {
    pub income: i64,
    pub spent: i64,
    pub net: i64,
    /// Net as a share of income. `None` without income.
    pub savings_rate: Option<f64>,
    pub days: i64,
    pub avg_daily_spend: i64,
    pub avg_monthly_spend: i64,
    pub rows: usize,
    pub debits: usize,
    pub credits: usize,
    /// Rows left out because they are moves between own accounts.
    pub left_out: usize,
    /// Spending no rule named, and its share of all spending.
    pub unnamed_spend: i64,
    pub unnamed_share: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Share {
    pub name: String,
    pub spent: i64,
    pub count: usize,
    pub share: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Block {
    pub figures: Figures,
    pub categories: Vec<Share>,
    pub merchants: Vec<Total>,
    /// Spending per tag. A row with two tags counts under both, so these do not add up to the total.
    pub tags: Vec<Total>,
    pub months: Vec<Bucket>,
    /// Spending and count per weekday, Monday first.
    pub weekdays: [(i64, usize); 7],
    pub largest: Vec<Line>,
    /// Every spending row, newest first.
    pub expenses: Vec<Line>,
    /// Every row, oldest first, with the running balance.
    pub ledger: Vec<Line>,
}

#[derive(Debug, Clone)]
pub struct AccountReport {
    pub id: i64,
    pub name: String,
    pub bank: String,
    pub customer_id: String,
    pub account_no: String,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub opening: i64,
    pub closing: i64,
    pub block: Block,
}

#[derive(Debug)]
pub struct Report {
    pub generated: NaiveDate,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub scope: String,
    pub counts_transfers: bool,
    pub accounts: Vec<AccountReport>,
    pub all: Block,
    pub balance: i64,
    pub month_pace: Option<MonthPace>,
    pub year: Option<YearProjection>,
    pub runway: Option<BalanceProjection>,
    pub recurring: Vec<Recurring>,
    pub tag_colors: std::collections::HashMap<String, (u8, u8, u8)>,
}

/// One slice of a pie chart.
#[derive(Debug, Clone)]
pub struct Slice {
    pub name: String,
    pub spent: i64,
    pub share: f64,
    pub rgb: (u8, u8, u8),
}

/// Colors for pie slices. Each one has 3:1 or more against white, and the order keeps
/// neighbours apart. The list also names each slice with its value, so color is never alone.
const PALETTE: [(u8, u8, u8); 7] = [
    (0xF4, 0x62, 0x3A),
    (0x2F, 0x6F, 0x8F),
    (0x6C, 0x8F, 0x3A),
    (0xC9, 0x97, 0x2B),
    (0x8A, 0x5A, 0x44),
    (0x2E, 0x8B, 0x7A),
    (0xB8, 0x4F, 0x6B),
];
const OTHER: (u8, u8, u8) = (0x8A, 0x8E, 0x96);

/// The seven largest categories, and the rest together as "Everything else".
pub fn slices(cats: &[Share]) -> Vec<Slice> {
    let pos: Vec<&Share> = cats.iter().filter(|c| c.spent > 0).collect();
    let mut out: Vec<Slice> = pos
        .iter()
        .take(PALETTE.len())
        .enumerate()
        .map(|(i, c)| Slice {
            name: c.name.clone(),
            spent: c.spent,
            share: c.share,
            rgb: PALETTE[i],
        })
        .collect();
    if pos.len() > PALETTE.len() {
        let rest = &pos[PALETTE.len()..];
        out.push(Slice {
            name: "Everything else".into(),
            spent: rest.iter().map(|c| c.spent).sum(),
            share: rest.iter().map(|c| c.share).sum(),
            rgb: OTHER,
        });
    }
    out
}

fn name_of(a: &Account) -> String {
    let tail = fmt::mask(&a.account_no);
    if a.label.is_empty() {
        format!("{} {tail}", a.bank.name())
    } else {
        format!("{} ({tail})", a.label)
    }
}

fn row(t: &Tx) -> Row {
    Row {
        date: t.txn.date,
        amount: t.txn.amount,
        category: t.category.clone(),
        merchant: t.merchant.clone(),
    }
}

fn line(t: &Tx, account: &str, amount: i64) -> Line {
    Line {
        date: t.txn.date,
        account: account.to_string(),
        narration: t.txn.narration.clone(),
        merchant: t.merchant.clone(),
        category: t.category.clone(),
        amount,
        balance: t.txn.balance,
        tags: t.all_tags(),
    }
}

fn block(txs: &[(&Tx, &str)], o: &Options) -> Block {
    let rows: Vec<Row> = txs.iter().map(|(t, _)| row(t)).collect();
    let (Some(from), Some(to)) = (
        rows.iter().map(|r| r.date).min(),
        rows.iter().map(|r| r.date).max(),
    ) else {
        return Block::default();
    };
    let months = reports::breakdown(&rows, o, Period::Month);
    let income: i64 = months.iter().map(|b| b.income).sum();
    let spent: i64 = months.iter().map(|b| b.spent).sum();
    let cats = reports::by_category(&rows, o, from, to);
    let positive: i64 = cats.iter().map(|c| c.spent.max(0)).sum();
    let categories: Vec<Share> = cats
        .iter()
        .map(|c| Share {
            name: c.name.clone(),
            spent: c.spent,
            count: c.count,
            share: if positive > 0 {
                c.spent.max(0) as f64 / positive as f64
            } else {
                0.0
            },
        })
        .collect();
    let unnamed_spend = cats
        .iter()
        .find(|c| c.name == "Uncategorized")
        .map_or(0, |c| c.spent);
    let days = (to - from).num_days() + 1;
    let mut weekdays = [(0i64, 0usize); 7];
    let mut tag_totals: std::collections::HashMap<String, (i64, usize)> = Default::default();
    let mut expenses = Vec::new();
    let mut ledger = Vec::new();
    let (mut debits, mut credits, mut left_out) = (0, 0, 0);
    for (t, acct) in txs {
        let r = row(t);
        if t.txn.amount < 0 {
            debits += 1;
        } else {
            credits += 1;
        }
        if reports::is_ignored(&r, o) {
            left_out += 1;
        }
        if let Some(a) = reports::spend_of(&r, o) {
            let w = &mut weekdays[t.txn.date.weekday().num_days_from_monday() as usize];
            w.0 += a;
            w.1 += 1;
            for tag in t.all_tags() {
                let e = tag_totals.entry(tag).or_default();
                e.0 += a;
                e.1 += 1;
            }
            expenses.push(line(t, acct, a));
        }
        ledger.push(line(t, acct, t.txn.amount));
    }
    expenses.sort_by_key(|l| std::cmp::Reverse(l.date));
    let mut largest = expenses.clone();
    largest.sort_by_key(|l| std::cmp::Reverse(l.amount));
    largest.truncate(5);
    ledger.sort_by_key(|l| l.date);
    let mut tags: Vec<Total> = tag_totals
        .into_iter()
        .map(|(name, (spent, count))| Total { name, spent, count })
        .collect();
    tags.sort_by(|a, b| b.spent.cmp(&a.spent).then(a.name.cmp(&b.name)));
    Block {
        tags,
        figures: Figures {
            income,
            spent,
            net: income - spent,
            savings_rate: (income > 0).then(|| (income - spent) as f64 / income as f64),
            days,
            avg_daily_spend: spent / days,
            avg_monthly_spend: spent / months.len().max(1) as i64,
            rows: txs.len(),
            debits,
            credits,
            left_out,
            unnamed_spend,
            unnamed_share: (spent > 0).then(|| unnamed_spend as f64 / spent as f64),
        },
        categories,
        merchants: reports::top_merchants(&rows, o, from, to, 10),
        months,
        weekdays,
        largest,
        expenses,
        ledger,
    }
}

impl Report {
    pub fn build(i: &Input) -> Report {
        let o = Options {
            exclude: i.exclude.clone(),
        };
        let in_range = |t: &&Tx| {
            i.range
                .is_none_or(|(a, b)| t.txn.date >= a && t.txn.date <= b)
        };
        let chosen: Vec<&Account> = i
            .accounts
            .iter()
            .filter(|a| i.account.is_none_or(|id| id == a.id))
            .collect();
        let mut accounts = Vec::new();
        let mut everything: Vec<(&Tx, String)> = Vec::new();
        let mut balance = 0;
        for a in &chosen {
            let name = name_of(a);
            let mut mine: Vec<&Tx> = i
                .txs
                .iter()
                .filter(|t| t.account_id == a.id)
                .filter(in_range)
                .collect();
            // Input is newest first and keeps stored order inside a day, so a stable sort by
            // date gives the stored order, oldest first.
            mine.sort_by_key(|t| t.txn.date);
            let (opening, closing) = match (mine.first(), mine.last()) {
                (Some(f), Some(l)) => (f.txn.balance - f.txn.amount, l.txn.balance),
                _ => (0, 0),
            };
            balance += closing;
            let pairs: Vec<(&Tx, &str)> = mine.iter().map(|t| (*t, name.as_str())).collect();
            accounts.push(AccountReport {
                id: a.id,
                name: name.clone(),
                bank: a.bank.name().to_string(),
                customer_id: a.customer_id.clone(),
                account_no: a.account_no.clone(),
                from: mine.first().map(|t| t.txn.date),
                to: mine.last().map(|t| t.txn.date),
                opening,
                closing,
                block: block(&pairs, &o),
            });
            everything.extend(mine.into_iter().map(|t| (t, name.clone())));
        }
        let pairs: Vec<(&Tx, &str)> = everything.iter().map(|(t, n)| (*t, n.as_str())).collect();
        let all = block(&pairs, &o);
        let rows: Vec<Row> = everything.iter().map(|(t, _)| row(t)).collect();
        let as_of = rows.iter().map(|r| r.date).max();
        let (month_pace, year, runway, recurring) = match as_of {
            Some(d) => (
                Some(reports::month_pace(&rows, &o, d)),
                reports::year_projection(&rows, &o, d, 3),
                reports::balance_projection(&rows, &o, d, balance, 3, 6),
                reports::recurring(&rows, &o, d),
            ),
            None => (None, None, None, vec![]),
        };
        let scope = if chosen.len() == 1 {
            name_of(chosen[0])
        } else {
            format!("All accounts ({})", chosen.len())
        };
        Report {
            generated: i.today,
            from: rows.iter().map(|r| r.date).min(),
            to: as_of,
            scope,
            counts_transfers: i.exclude.is_empty(),
            accounts,
            all,
            balance,
            month_pace,
            year,
            runway,
            recurring,
            tag_colors: i
                .tag_colors
                .iter()
                .filter_map(|(t, c)| Some((t.clone(), crate::tags::parse_color(c)?)))
                .collect(),
        }
    }

    pub fn period(&self) -> String {
        match (self.from, self.to) {
            (Some(a), Some(b)) => format!("{} to {}", fmt::date(a), fmt::date(b)),
            _ => "No transactions".into(),
        }
    }
}

/// The user's data as TOML, in full, with merchant and category on each row.
/// `bahi_backup.toml` (`Store::backup`) holds the same layout without the extra fields.
pub fn data_toml(i: &Input) -> Result<String, String> {
    let mut b = Backup::new(i.today);
    let (mut income, mut spent, mut n) = (0, 0, 0);
    let o = Options {
        exclude: i.exclude.clone(),
    };
    let (mut from, mut to): (Option<NaiveDate>, Option<NaiveDate>) = (None, None);
    for a in i
        .accounts
        .iter()
        .filter(|a| i.account.is_none_or(|id| id == a.id))
    {
        let mut mine: Vec<&Tx> = i
            .txs
            .iter()
            .filter(|t| t.account_id == a.id)
            .filter(|t| {
                i.range
                    .is_none_or(|(x, y)| t.txn.date >= x && t.txn.date <= y)
            })
            .collect();
        mine.sort_by_key(|t| t.txn.date);
        for t in &mine {
            let r = row(t);
            income += reports::income_of(&r, &o).unwrap_or(0);
            spent += reports::spend_of(&r, &o).unwrap_or(0);
            from = from.min(Some(t.txn.date)).or(Some(t.txn.date));
            to = to.max(Some(t.txn.date));
        }
        n += mine.len();
        b.accounts.push(AccountData {
            bank: a.bank.code().into(),
            customer_id: a.customer_id.clone(),
            account_no: a.account_no.clone(),
            label: a.label.clone(),
            transactions: mine
                .iter()
                .map(|t| TxnData {
                    date: t.txn.date.to_string(),
                    narration: t.txn.narration.clone(),
                    reference: t.txn.reference.clone(),
                    amount: t.txn.amount,
                    balance: t.txn.balance,
                    merchant: t.merchant.clone(),
                    category: t.category.clone(),
                    tags: t.tags.clone(),
                    auto_tags: t.auto_tags.clone(),
                })
                .collect(),
        });
    }
    b.categories = i.categories.to_vec();
    b.patterns = i
        .patterns
        .iter()
        .map(|p| PatternData {
            merchant: p.merchant.clone(),
            category: p.category.clone(),
            regex: p.regex.clone(),
            tags: i.pattern_tags.get(&p.id).cloned().unwrap_or_default(),
        })
        .collect();
    b.summary = Some(DataSummary {
        accounts: b.accounts.len(),
        transactions: n,
        from: from.map(|d| d.to_string()),
        to: to.map(|d| d.to_string()),
        income,
        spent,
    });
    b.to_toml()
}

#[cfg(test)]
pub(crate) mod testdata {
    use super::*;
    use crate::bank::Bank;

    pub fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    pub fn accounts() -> Vec<Account> {
        vec![
            Account {
                id: 1,
                bank: Bank::Hdfc,
                customer_id: "98765432".into(),
                account_no: "50100111122223".into(),
                label: "Salary".into(),
            },
            Account {
                id: 2,
                bank: Bank::Axis,
                customer_id: "11112222".into(),
                account_no: "9190000011".into(),
                label: String::new(),
            },
        ]
    }

    /// Newest first, as the app holds them. Strings carry quotes, commas and a formula start.
    pub fn txs() -> Vec<Tx> {
        let t =
            |id, m, day, amount, balance, n: &str, merchant: Option<&str>, cat: Option<&str>| Tx {
                id: (m * 100 + day) as i64,
                tags: if merchant == Some("Swiggy") {
                    vec!["team lunch".into()]
                } else {
                    vec![]
                },
                auto_tags: if merchant == Some("Zomato") {
                    vec!["office".into()]
                } else {
                    vec![]
                },
                account_id: id,
                txn: Txn {
                    date: d(m, day),
                    narration: n.into(),
                    reference: String::new(),
                    amount,
                    balance,
                },
                merchant: merchant.map(Into::into),
                category: cat.map(Into::into),
            };
        vec![
            t(
                1,
                6,
                20,
                -45_000,
                955_000,
                "UPI/SWIGGY, \"order\" <b>",
                Some("Swiggy"),
                Some("Food"),
            ),
            t(1, 6, 5, 1_000_000, 1_000_000, "NEFT SALARY", None, None),
            t(
                2,
                5,
                28,
                -120_000,
                80_000,
                "=HYPERLINK(\"x\")",
                Some("Amazon"),
                Some("Shopping"),
            ),
            t(
                1,
                5,
                20,
                -30_000,
                0,
                "UPI/ZOMATO",
                Some("Zomato"),
                Some("Food"),
            ),
            t(
                2,
                5,
                10,
                200_000,
                200_000,
                "To own account",
                Some("Own transfer"),
                Some("Transfers"),
            ),
            t(1, 4, 2, -9_000, 30_000, "No rule matches this", None, None),
        ]
    }

    pub fn report() -> Report {
        let (a, t) = (accounts(), txs());
        Report::build(&Input {
            accounts: &a,
            txs: &t,
            patterns: &[],
            pattern_tags: &Default::default(),
            categories: &[],
            tag_rules: &[],
            tag_colors: &Default::default(),
            exclude: vec!["Transfers".into()],
            account: None,
            range: None,
            today: d(7, 1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use testdata::*;

    #[test]
    fn totals_and_balances() {
        let r = report();
        let f = &r.all.figures;
        assert_eq!(f.income, 1_000_000);
        assert_eq!(f.spent, 45_000 + 120_000 + 30_000 + 9_000);
        assert_eq!(f.net, f.income - f.spent);
        assert_eq!(f.left_out, 1);
        assert_eq!(f.rows, 6);
        // The own-account move is out of both totals.
        assert_eq!(r.all.expenses.len(), 4);
        let a = &r.accounts[0];
        assert_eq!((a.opening, a.closing), (39_000, 955_000));
        assert_eq!(r.balance, 955_000 + 80_000);
        assert_eq!(a.block.ledger.first().unwrap().date, d(4, 2));
        assert_eq!(r.all.largest[0].amount, 120_000);
        assert_eq!(f.unnamed_spend, 9_000);
        // One tag by hand, one from a rule.
        let tag = |n: &str| r.all.tags.iter().find(|t| t.name == n).map(|t| t.spent);
        assert_eq!(tag("team lunch"), Some(45_000));
        assert_eq!(tag("office"), Some(30_000));
    }

    #[test]
    fn scope_and_range_narrow_the_report() {
        let (a, t) = (accounts(), txs());
        let one = Report::build(&Input {
            accounts: &a,
            txs: &t,
            patterns: &[],
            pattern_tags: &Default::default(),
            categories: &[],
            tag_rules: &[],
            tag_colors: &Default::default(),
            exclude: vec![],
            account: Some(2),
            range: Some((d(5, 1), d(5, 31))),
            today: d(7, 1),
        });
        assert_eq!(one.accounts.len(), 1);
        assert_eq!(one.all.figures.rows, 2);
        assert!(one.counts_transfers);
        // Counted, the 2,000 credit in "Transfers" is a spending category, so it lowers spending.
        assert_eq!(one.all.figures.spent, 120_000 - 200_000);
    }

    #[test]
    fn an_empty_report_does_not_panic() {
        let r = Report::build(&Input {
            accounts: &[],
            txs: &[],
            patterns: &[],
            pattern_tags: &Default::default(),
            categories: &[],
            tag_rules: &[],
            tag_colors: &Default::default(),
            exclude: vec![],
            account: None,
            range: None,
            today: d(7, 1),
        });
        assert_eq!(r.period(), "No transactions");
        assert!(r.accounts.is_empty());
    }

    #[test]
    fn data_toml_keeps_everything_and_restores() {
        let (a, t) = (accounts(), txs());
        let text = data_toml(&Input {
            accounts: &a,
            txs: &t,
            patterns: &[],
            pattern_tags: &Default::default(),
            categories: &[],
            tag_rules: &[],
            tag_colors: &Default::default(),
            exclude: vec!["Transfers".into()],
            account: None,
            range: None,
            today: d(7, 1),
        })
        .unwrap();
        assert!(text.contains("merchant = \"Swiggy\""));
        assert!(text.contains("98765432"));
        let b = Backup::from_toml(&text).unwrap();
        assert_eq!(b.summary.as_ref().unwrap().transactions, 6);
        let mut s = crate::store::Store::in_memory().unwrap();
        assert_eq!(s.restore(&b).unwrap().added, 6);
    }
}
