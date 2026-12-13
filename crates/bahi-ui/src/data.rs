//! Everything the screens read. It is loaded from the store, and reloaded after a change.

use bahi_core::{
    patterns::Pattern,
    reports::Row,
    rules::{Rule, Sorter},
    store::{Account, Store},
};
use chrono::NaiveDate;

pub use bahi_core::export::Tx;

pub struct AccountInfo {
    pub account: Account,
    pub rows: usize,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub balance: Option<i64>,
}

/// Counts every `Data::load`, so a screen can tell when its cached numbers are stale.
static LOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub struct Data {
    /// Changes with every load.
    pub version: u64,
    pub accounts: Vec<AccountInfo>,
    /// Every row of every account, newest first.
    pub txs: Vec<Tx>,
    /// Every pattern, the user's first, then the built-in ones. This is the match order.
    pub patterns: Vec<Pattern>,
    /// Every rule in the order it runs.
    pub rules: Vec<Rule>,
    /// Every category with its number of rules.
    pub categories: Vec<(String, usize)>,
    /// Tag to "#RRGGBB".
    pub tag_colors: std::collections::HashMap<String, String>,
    /// Every tag in use (by hand or by rule) and how many rows carry it.
    pub tags: Vec<(String, usize)>,
    pub sorter: Sorter,
    pub as_of: Option<NaiveDate>,
    /// Rows that are one half of a move between two of the user's accounts.
    pub own_moves: usize,
}

impl Data {
    pub fn load(store: &Store) -> Result<Data, String> {
        let patterns = store.patterns().map_err(|e| e.to_string())?;
        let rules = store.rules().map_err(|e| e.to_string())?;
        let sorter = Sorter::new(&patterns, &rules)?;
        let categories = store.categories().map_err(|e| e.to_string())?;
        let (txs, own_moves) = bahi_core::export::collect(store, &sorter)?;
        let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
        for t in &txs {
            for tag in t.all_tags() {
                *counts.entry(tag).or_default() += 1;
            }
        }
        let tag_colors = store.tag_colors().map_err(|e| e.to_string())?;
        // A tag with a color but no rows still shows, so its color can be changed.
        for t in tag_colors.keys() {
            counts.entry(t.clone()).or_default();
        }
        let tags = counts.into_iter().collect();
        let mut accounts = Vec::new();
        for account in store.accounts().map_err(|e| e.to_string())? {
            let rows = store.txns(account.id).map_err(|e| e.to_string())?;
            accounts.push(AccountInfo {
                rows: rows.len(),
                from: rows.first().map(|t| t.date),
                to: rows.last().map(|t| t.date),
                balance: rows.last().map(|t| t.balance),
                account,
            });
        }
        let as_of = txs.first().map(|t| t.txn.date);
        Ok(Data {
            version: LOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            accounts,
            txs,
            patterns,
            rules,
            categories,
            tag_colors,
            tags,
            sorter,
            as_of,
            own_moves,
        })
    }

    /// Report rows for one account, or for all accounts.
    pub fn rows(&self, account: Option<i64>) -> Vec<Row> {
        self.txs
            .iter()
            .filter(|t| account.is_none_or(|a| a == t.account_id))
            .map(|t| Row {
                date: t.txn.date,
                amount: t.txn.amount,
                category: t.category.clone(),
                merchant: t.merchant.clone(),
            })
            .collect()
    }

    /// The rows for the Recurring screen: each with its narration, so a charge that no pattern
    /// labels can still be found.
    pub fn recurring_input(&self, account: Option<i64>) -> Vec<(Row, String)> {
        self.txs
            .iter()
            .filter(|t| account.is_none_or(|a| a == t.account_id))
            .map(|t| {
                let r = Row {
                    date: t.txn.date,
                    amount: t.txn.amount,
                    category: t.category.clone(),
                    merchant: t.merchant.clone(),
                };
                (r, t.txn.narration.clone())
            })
            .collect()
    }

    /// Sum of each selected account's latest balance.
    pub fn balance(&self, account: Option<i64>) -> i64 {
        self.accounts
            .iter()
            .filter(|a| account.is_none_or(|id| id == a.account.id))
            .filter_map(|a| a.balance)
            .sum()
    }
}

pub fn account_name(a: &Account) -> String {
    let tail: String = a
        .account_no
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if a.label.is_empty() {
        format!("{} ending {tail}", a.bank.name())
    } else {
        format!("{} ({tail})", a.label)
    }
}

impl Data {
    /// The label of a pattern, by id.
    pub fn pattern_label(&self, id: i64) -> &str {
        self.patterns
            .iter()
            .find(|p| p.id == id)
            .map_or("(deleted pattern)", |p| p.label.as_str())
    }

    /// The patterns of a rule, by label.
    /// The name of a rule, or else the labels of its patterns.
    pub fn rule_label(&self, r: &bahi_core::rules::Rule) -> String {
        if !r.name.is_empty() {
            return r.name.clone();
        }
        if r.patterns.is_empty() {
            return "Any pattern".into();
        }
        self.rule_patterns(r)
    }

    pub fn rule_patterns(&self, r: &bahi_core::rules::Rule) -> String {
        let labels: Vec<&str> = r.patterns.iter().map(|&p| self.pattern_label(p)).collect();
        labels.join(" or ")
    }

    /// The color of a tag as an egui color, if it has one.
    pub fn tag_color(&self, tag: &str) -> Option<eframe::egui::Color32> {
        let (r, g, b) = bahi_core::tags::parse_color(self.tag_colors.get(tag)?)?;
        Some(eframe::egui::Color32::from_rgb(r, g, b))
    }
}
