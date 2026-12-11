//! All user data as one TOML file, and the way back.
//!
//! `bahi_backup.toml` holds every account with its rows, and the user's own patterns. A fresh
//! install reads it with `Store::restore`. Restoring into a store that already has data adds only
//! what is missing. Passwords are never stored anywhere, so none is in the file.
//!
//! The data export uses the same layout and adds fields that a restore ignores: the merchant and
//! category of each row, and a summary.

use crate::{Statement, Txn, bank::Bank, store::Store};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "bahi-backup";
pub const VERSION: u32 = 1;
pub const FILE_NAME: &str = "bahi_backup.toml";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    /// Day the file was made, ISO.
    pub created: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
    #[serde(default)]
    pub accounts: Vec<AccountData>,
    /// Every category, so an empty one survives a restore.
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub patterns: Vec<PatternData>,
    /// Older backups only: a tag with a regex of its own. A restore turns each into a tag on a
    /// pattern. A new backup never writes this.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tag_rules: Vec<TagRuleData>,
    #[serde(default)]
    pub tag_colors: Vec<TagColorData>,
}

/// Totals for the data export. A restore ignores them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Summary {
    pub accounts: usize,
    pub transactions: usize,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Paise.
    pub income: i64,
    /// Paise.
    pub spent: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountData {
    /// "hdfc", "axis" or "idfc".
    pub bank: String,
    pub customer_id: String,
    pub account_no: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub transactions: Vec<TxnData>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TxnData {
    pub date: String,
    pub narration: String,
    #[serde(default)]
    pub reference: String,
    /// Paise. Credit positive, debit negative.
    pub amount: i64,
    /// Paise.
    pub balance: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merchant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Tags added by hand. A restore brings them back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Tags that tag rules gave the row. A restore ignores them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatternData {
    pub merchant: String,
    /// Empty for a pattern that only adds tags.
    #[serde(default)]
    pub category: String,
    pub regex: String,
    /// Tags the pattern adds to the rows it matches.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TagRuleData {
    pub tag: String,
    pub regex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TagColorData {
    pub tag: String,
    /// "#RRGGBB"
    pub color: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub accounts: usize,
    pub added: usize,
    pub skipped: usize,
    pub patterns_added: usize,
    pub tag_rules_added: usize,
    pub tags_added: usize,
    pub tag_colors_added: usize,
    pub categories_added: usize,
}

impl Backup {
    pub fn new(created: NaiveDate) -> Backup {
        Backup {
            format: FORMAT.into(),
            version: VERSION,
            created: created.to_string(),
            summary: None,
            accounts: vec![],
            categories: vec![],
            patterns: vec![],
            tag_rules: vec![],
            tag_colors: vec![],
        }
    }

    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn from_toml(text: &str) -> Result<Backup, String> {
        let b: Backup = toml::from_str(text).map_err(|e| format!("not a Bahi backup: {e}"))?;
        if b.format != FORMAT {
            return Err(format!("not a Bahi backup (format \"{}\")", b.format));
        }
        if b.version > VERSION {
            return Err(format!(
                "this backup is version {}. This Bahi reads up to version {VERSION}. Update Bahi.",
                b.version
            ));
        }
        Ok(b)
    }
}

impl Store {
    /// Every account with its rows, and the user's own patterns.
    pub fn backup(&self, today: NaiveDate) -> Result<Backup, String> {
        let e = |e: rusqlite::Error| e.to_string();
        let mut b = Backup::new(today);
        let manual = self.manual_tags().map_err(e)?;
        for a in self.accounts().map_err(e)? {
            let transactions = self
                .txns_with_ids(a.id)
                .map_err(e)?
                .into_iter()
                .map(|(id, t)| TxnData {
                    date: t.date.to_string(),
                    narration: t.narration,
                    reference: t.reference,
                    amount: t.amount,
                    balance: t.balance,
                    merchant: None,
                    category: None,
                    tags: manual.get(&id).cloned().unwrap_or_default(),
                    auto_tags: vec![],
                })
                .collect();
            b.accounts.push(AccountData {
                bank: a.bank.code().into(),
                customer_id: a.customer_id,
                account_no: a.account_no,
                label: a.label,
                transactions,
            });
        }
        let links = self.pattern_tags().map_err(e)?;
        b.categories = self
            .categories()
            .map_err(e)?
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        b.patterns = self
            .patterns()
            .map_err(e)?
            .into_iter()
            .map(|p| PatternData {
                tags: links.get(&p.id).cloned().unwrap_or_default(),
                merchant: p.merchant,
                category: p.category,
                regex: p.regex,
            })
            .collect();
        let mut colors: Vec<TagColorData> = self
            .tag_colors()
            .map_err(e)?
            .into_iter()
            .map(|(tag, color)| TagColorData { tag, color })
            .collect();
        colors.sort_by(|a, b| a.tag.cmp(&b.tag));
        b.tag_colors = colors;
        Ok(b)
    }

    /// Add `tags` to the tags a pattern already has. Returns how many were new.
    fn link_tags(
        &self,
        id: i64,
        tags: &[String],
        links: &mut std::collections::HashMap<i64, Vec<String>>,
    ) -> Result<usize, String> {
        let have = links.entry(id).or_default();
        let new: Vec<String> = tags
            .iter()
            .filter_map(|t| crate::tags::normalize(t))
            .filter(|t| !have.contains(t))
            .collect();
        if new.is_empty() {
            return Ok(0);
        }
        have.extend(new.iter().cloned());
        self.set_pattern_tags(id, have)?;
        Ok(new.len())
    }

    /// Add what the backup holds. Rows and patterns already stored are skipped. A label is set
    /// only when the account has none yet. The whole backup is checked before anything is written.
    pub fn restore(&mut self, b: &Backup) -> Result<Restored, String> {
        let e = |e: rusqlite::Error| e.to_string();
        // Check everything first, so a bad file changes nothing.
        let mut parsed = Vec::new();
        for a in &b.accounts {
            let bank = Bank::from_code(&a.bank)
                .ok_or_else(|| format!("unknown bank \"{}\" in the backup", a.bank))?;
            let mut txns = Vec::new();
            for t in &a.transactions {
                let date = NaiveDate::parse_from_str(&t.date, "%Y-%m-%d")
                    .map_err(|_| format!("bad date \"{}\" in the backup", t.date))?;
                txns.push(Txn {
                    date,
                    narration: t.narration.clone(),
                    reference: t.reference.clone(),
                    amount: t.amount,
                    balance: t.balance,
                });
            }
            parsed.push((bank, a, txns));
        }
        for p in &b.patterns {
            crate::patterns::validate(&p.regex)
                .map_err(|m| format!("bad pattern \"{}\": {m}", p.merchant))?;
            for t in &p.tags {
                crate::tags::normalize(t)
                    .ok_or_else(|| format!("bad tag \"{t}\" in the backup"))?;
            }
        }

        for a in &b.accounts {
            for t in a.transactions.iter().flat_map(|t| &t.tags) {
                crate::tags::normalize(t)
                    .ok_or_else(|| format!("bad tag \"{t}\" in the backup"))?;
            }
        }
        for r in &b.tag_rules {
            crate::tags::normalize(&r.tag)
                .ok_or_else(|| format!("bad tag \"{}\" in the backup", r.tag))?;
            crate::patterns::validate(&r.regex)
                .map_err(|m| format!("bad tag rule \"{}\": {m}", r.tag))?;
        }

        for c in &b.tag_colors {
            crate::tags::normalize(&c.tag)
                .ok_or_else(|| format!("bad tag \"{}\" in the backup", c.tag))?;
            crate::tags::parse_color(&c.color)
                .ok_or_else(|| format!("bad color \"{}\" in the backup", c.color))?;
        }

        let mut out = Restored::default();
        // A color the user already chose here is kept.
        let have = self.tag_colors().map_err(e)?;
        for c in &b.tag_colors {
            let tag = crate::tags::normalize(&c.tag).unwrap_or_default();
            if !have.contains_key(&tag) {
                self.set_tag_color(&tag, &c.color)?;
                out.tag_colors_added += 1;
            }
        }
        for (bank, a, txns) in parsed {
            let (opening, closing) = match (txns.first(), txns.last()) {
                (Some(f), Some(l)) => (f.balance - f.amount, l.balance),
                _ => (0, 0),
            };
            let s = Statement {
                customer_id: a.customer_id.clone(),
                account_no: a.account_no.clone(),
                opening,
                closing,
                txns,
            };
            let r = self.import(bank, &s, "backup").map_err(e)?;
            // Tags go by the same key `import` used: date, amount, balance and the repeat count.
            let mut seen: std::collections::HashMap<(NaiveDate, i64, i64), i64> =
                Default::default();
            for (t, data) in s.txns.iter().zip(&a.transactions) {
                let nth = seen
                    .entry((t.date, t.amount, t.balance))
                    .and_modify(|n| *n += 1)
                    .or_insert(0);
                if data.tags.is_empty() {
                    continue;
                }
                if let Some(id) = self.find_txn(r.account_id, t, *nth).map_err(e)? {
                    let have = self
                        .manual_tags()
                        .map_err(e)?
                        .remove(&id)
                        .unwrap_or_default();
                    for tag in &data.tags {
                        let tag = crate::tags::normalize(tag).unwrap_or_default();
                        if !have.contains(&tag) {
                            self.add_tag(id, &tag)?;
                            out.tags_added += 1;
                        }
                    }
                }
            }
            out.accounts += 1;
            out.added += r.added;
            out.skipped += r.skipped;
            if !a.label.is_empty() {
                let current = self
                    .accounts()
                    .map_err(e)?
                    .into_iter()
                    .find(|x| x.id == r.account_id)
                    .map(|x| x.label)
                    .unwrap_or_default();
                if current.is_empty() {
                    self.set_label(r.account_id, &a.label).map_err(e)?;
                }
            }
        }
        for name in &b.categories {
            if !name.trim().is_empty() && self.add_category(name).is_ok() {
                out.categories_added += 1;
            }
        }
        let mut have = self.patterns().map_err(e)?;
        let mut links = self.pattern_tags().map_err(e)?;
        for p in &b.patterns {
            let found = have
                .iter()
                .find(|h| {
                    h.merchant == p.merchant && h.category == p.category && h.regex == p.regex
                })
                .map(|h| h.id);
            let id = match found {
                Some(id) => id,
                None => {
                    let id = self
                        .add_pattern(&p.merchant, &p.category, &p.regex)
                        .map_err(|e| format!("{e:?}"))?;
                    out.patterns_added += 1;
                    have = self.patterns().map_err(e)?;
                    id
                }
            };
            out.tag_rules_added += self.link_tags(id, &p.tags, &mut links)?;
        }
        // Older backups: a tag with its own regex becomes a tag on a pattern.
        for r in &b.tag_rules {
            let found = have.iter().find(|h| h.regex == r.regex).map(|h| h.id);
            let id = match found {
                Some(id) => id,
                None => {
                    let id = self
                        .add_pattern(&r.tag, "", &r.regex)
                        .map_err(|e| format!("{e:?}"))?;
                    out.patterns_added += 1;
                    have = self.patterns().map_err(e)?;
                    id
                }
            };
            out.tag_rules_added += self.link_tags(id, std::slice::from_ref(&r.tag), &mut links)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, day).unwrap()
    }

    fn sample() -> Store {
        let mut s = Store::in_memory().unwrap();
        let t = |day, amount, balance, n: &str| Txn {
            date: d(day),
            narration: n.into(),
            reference: String::new(),
            amount,
            balance,
        };
        let st = Statement {
            customer_id: "C1".into(),
            account_no: "123456".into(),
            opening: 100_000,
            closing: 70_000,
            // Same date, amount and balance twice: the repeat counter must survive a round trip.
            txns: vec![
                t(1, -10_000, 90_000, "UPI/SWIGGY \"quoted\" \\ back"),
                t(2, -10_000, 80_000, "A"),
                t(2, 10_000, 90_000, "refund"),
                t(2, -10_000, 80_000, "A"),
                t(3, -10_000, 70_000, "B"),
            ],
        };
        s.import(Bank::Axis, &st, "x.pdf").unwrap();
        let id = s.accounts().unwrap()[0].id;
        s.set_label(id, "Salary").unwrap();
        s.add_pattern("Mine", "Fun", "MINE\\d+").unwrap();
        let lunch = s.add_pattern("Lunch", "", "LUNCHSPOT").unwrap();
        s.set_pattern_tags(lunch, &["Team Lunch".to_string()])
            .unwrap();
        s.set_tag_color("Team Lunch", "#f4623a").unwrap();
        let ids = s.txns_with_ids(id).unwrap();
        // Tag the second of the two identical rows, to prove the repeat counter is honoured.
        s.add_tag(ids[3].0, "office").unwrap();
        s
    }

    #[test]
    fn round_trip_into_a_fresh_store() {
        let text = sample().backup(d(9)).unwrap().to_toml().unwrap();
        assert!(text.contains("format = \"bahi-backup\""));
        let b = Backup::from_toml(&text).unwrap();
        let mut fresh = Store::in_memory().unwrap();
        let r = fresh.restore(&b).unwrap();
        assert_eq!(
            (r.accounts, r.added, r.skipped, r.patterns_added),
            (1, 5, 0, 2)
        );
        let again = fresh.backup(d(9)).unwrap();
        assert_eq!(again, b);
        assert_eq!(fresh.accounts().unwrap()[0].label, "Salary");
    }

    #[test]
    fn restoring_twice_adds_nothing() {
        let b = sample().backup(d(9)).unwrap();
        let mut s = Store::in_memory().unwrap();
        s.restore(&b).unwrap();
        let r = s.restore(&b).unwrap();
        assert_eq!((r.added, r.skipped, r.patterns_added), (0, 5, 0));
        assert_eq!(
            (r.tag_rules_added, r.tags_added, r.tag_colors_added),
            (0, 0, 0)
        );
    }

    #[test]
    fn bad_files_are_refused_and_change_nothing() {
        assert!(Backup::from_toml("hello = 1").is_err());
        assert!(Backup::from_toml("format = \"other\"\nversion = 1\ncreated = \"x\"").is_err());
        assert!(
            Backup::from_toml("format = \"bahi-backup\"\nversion = 99\ncreated = \"x\"").is_err()
        );
        let mut b = sample().backup(d(9)).unwrap();
        b.patterns[0].regex = "(".into();
        let mut s = Store::in_memory().unwrap();
        assert!(s.restore(&b).is_err());
        assert!(s.accounts().unwrap().is_empty());
    }
}
