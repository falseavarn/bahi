//! All user data as one TOML file, and the way back.
//!
//! `bahi_backup.toml` holds every account with its rows, and the user's patterns and rules. A
//! fresh install reads it with `Store::restore`. Restoring into a store that already has data
//! adds only what is missing. Passwords are never stored anywhere, so none is in the file.
//!
//! The data export uses the same layout and adds fields that a restore ignores: the merchant of
//! each row, and a summary.
//!
//! Version 2 writes `pattern_groups` and `rules`. Version 1 wrote one `patterns` entry for each
//! regex, with a category and tags. A restore still reads that, and turns each into a pattern and
//! a rule.

use crate::{
    Statement, Txn,
    bank::Bank,
    patterns::Pattern,
    rules::{self, Rule, Step},
    store::Store,
    tags,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const FORMAT: &str = "bahi-backup";
pub const VERSION: u32 = 2;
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
    /// Patterns in match order.
    #[serde(default)]
    pub pattern_groups: Vec<GroupData>,
    /// Rules in the order they run.
    #[serde(default)]
    pub rules: Vec<RuleData>,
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
    /// None is Uncategorized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The user changed the category or tags by hand. A restore brings back the category and
    /// tags of such a row. Other rows are sorted by the rules.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GroupData {
    pub label: String,
    pub regexes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleData {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The labels of the patterns. An earlier file wrote one label as `pattern`.
    #[serde(alias = "pattern", deserialize_with = "one_or_many")]
    pub patterns: Vec<String>,
    /// The flow of boxes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step<String>>,
    /// The user disabled the flow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// An earlier file wrote one condition, category and tags in place of `steps`.
    #[serde(default, skip_serializing)]
    filter: String,
    #[serde(default, skip_serializing)]
    category: String,
    #[serde(default, skip_serializing)]
    tags: Vec<String>,
}

impl RuleData {
    fn flow(&self) -> Vec<Step<String>> {
        if self.steps.is_empty() {
            Step::simple(&self.filter, &self.category, &self.tags)
        } else {
            self.steps.clone()
        }
    }
}

fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Labels {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Labels::deserialize(d)? {
        Labels::One(s) => vec![s],
        Labels::Many(v) => v,
    })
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
    pub rules_added: usize,
    pub tags_added: usize,
    pub tag_colors_added: usize,
    pub categories_added: usize,
}

/// Patterns and rules as the file writes them: a rule names its pattern by label.
pub fn groups_and_rules(patterns: &[Pattern], rules: &[Rule]) -> (Vec<GroupData>, Vec<RuleData>) {
    let groups = patterns
        .iter()
        .map(|p| GroupData {
            label: p.label.clone(),
            regexes: p.regexes.clone(),
        })
        .collect();
    let rules = rules
        .iter()
        .filter_map(|r| {
            let labels: Vec<String> = r
                .patterns
                .iter()
                .filter_map(|id| patterns.iter().find(|p| p.id == *id))
                .map(|p| p.label.clone())
                .collect();
            // A rule whose patterns are all unknown would widen to every row.
            (!labels.is_empty() || r.patterns.is_empty()).then(|| RuleData {
                name: r.name.clone(),
                patterns: labels,
                steps: rules::map_patterns(&r.steps, &|id| {
                    patterns
                        .iter()
                        .find(|p| p.id == *id)
                        .map(|p| p.label.clone())
                }),
                off: r.off,
                filter: String::new(),
                category: String::new(),
                tags: vec![],
            })
        })
        .collect();
    (groups, rules)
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
            pattern_groups: vec![],
            rules: vec![],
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
        if b.version < VERSION {
            return Err(format!(
                "this backup is version {}, from an older Bahi. This Bahi reads version {VERSION}.",
                b.version
            ));
        }
        if b.version > VERSION {
            return Err(format!(
                "this backup is version {}. This Bahi reads version {VERSION}. Update Bahi.",
                b.version
            ));
        }
        Ok(b)
    }
}

/// Every condition can be read and every tag is a tag.
fn check_flow(steps: &[Step<String>], bad_tag: &dyn Fn(&str) -> String) -> Result<(), String> {
    for s in steps {
        match s {
            Step::Add { tags: list, .. } => {
                for t in list {
                    tags::normalize(t).ok_or_else(|| bad_tag(t))?;
                }
            }
            Step::If { when, yes, no, .. } => {
                crate::filter::RuleFilter::parse(when)
                    .map_err(|m| format!("bad rule condition \"{when}\": {m}"))?;
                check_flow(yes, bad_tag)?;
                check_flow(no, bad_tag)?;
            }
        }
    }
    Ok(())
}

impl Store {
    /// Every account with its rows, and the patterns and rules.
    pub fn backup(&self, today: NaiveDate) -> Result<Backup, String> {
        let e = |e: rusqlite::Error| e.to_string();
        let mut b = Backup::new(today);
        let rows = self.stored_rows().map_err(e)?;
        for a in self.accounts().map_err(e)? {
            let transactions = rows
                .iter()
                .filter(|r| r.account_id == a.id)
                .map(|r| TxnData {
                    date: r.txn.date.to_string(),
                    narration: r.txn.narration.clone(),
                    reference: r.txn.reference.clone(),
                    amount: r.txn.amount,
                    balance: r.txn.balance,
                    merchant: None,
                    category: r.category.clone(),
                    tags: r.tags.clone(),
                    edited: r.edited,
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
        b.categories = self
            .categories()
            .map_err(e)?
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        (b.pattern_groups, b.rules) =
            groups_and_rules(&self.patterns().map_err(e)?, &self.rules().map_err(e)?);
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

    /// Add what the backup holds. Rows, patterns and rules already stored are skipped. A label is
    /// set only when the account has none yet. The whole backup is checked before anything is
    /// written.
    pub fn restore(&mut self, b: &Backup) -> Result<Restored, String> {
        let e = |e: rusqlite::Error| e.to_string();
        let bad_tag = |t: &str| format!("bad tag \"{t}\" in the backup");
        // Check everything first, so a bad file changes nothing.
        let mut parsed = Vec::new();
        for a in &b.accounts {
            let bank = Bank::from_code(&a.bank)
                .ok_or_else(|| format!("unknown bank \"{}\" in the backup", a.bank))?;
            let mut txns = Vec::new();
            for t in &a.transactions {
                let date = NaiveDate::parse_from_str(&t.date, "%Y-%m-%d")
                    .map_err(|_| format!("bad date \"{}\" in the backup", t.date))?;
                for tag in &t.tags {
                    tags::normalize(tag).ok_or_else(|| bad_tag(tag))?;
                }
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
        let (groups, rules) = (&b.pattern_groups, &b.rules);
        let mut labels: HashSet<String> = self
            .patterns()
            .map_err(e)?
            .into_iter()
            .map(|p| p.label.to_lowercase())
            .collect();
        for g in groups {
            if g.label.trim().is_empty() {
                return Err("a pattern in the backup has no label".into());
            }
            labels.insert(
                g.label
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase(),
            );
            for r in &g.regexes {
                crate::patterns::validate(r)
                    .map_err(|m| format!("bad pattern \"{}\": {m}", g.label))?;
            }
        }
        for r in rules {
            for label in r.patterns.iter().chain(&rules::gives(&r.flow()).patterns) {
                let key = label.split_whitespace().collect::<Vec<_>>().join(" ");
                if !labels.contains(&key.to_lowercase()) {
                    return Err(format!(
                        "a rule in the backup needs the pattern \"{label}\""
                    ));
                }
            }
            check_flow(&r.flow(), &bad_tag)?;
            let given = rules::gives(&r.flow());
            if given.categories.is_empty() && given.tags.is_empty() {
                return Err(format!(
                    "the rule for \"{}\" has no category and no tags",
                    r.patterns.join(" or ")
                ));
            }
        }
        for c in &b.tag_colors {
            tags::normalize(&c.tag).ok_or_else(|| bad_tag(&c.tag))?;
            tags::parse_color(&c.color)
                .ok_or_else(|| format!("bad color \"{}\" in the backup", c.color))?;
        }

        {
            let s = &mut *self;
            let mut out = Restored::default();
            s.say(format!(
                "Restoring {} tag colors and {} categories",
                b.tag_colors.len(),
                b.categories.len()
            ));
            // A color the user already chose here is kept.
            let have = s.tag_colors().map_err(e)?;
            for c in &b.tag_colors {
                let tag = tags::normalize(&c.tag).unwrap_or_default();
                if !have.contains_key(&tag) {
                    s.set_tag_color(&tag, &c.color)?;
                    out.tag_colors_added += 1;
                }
            }
            for name in &b.categories {
                if !name.trim().is_empty() && s.add_category(name).is_ok() {
                    out.categories_added += 1;
                }
            }
            // Patterns, then rules, so the rows that come next are sorted at once.
            for (i, g) in groups.iter().enumerate() {
                s.say(format!(
                    "Restoring pattern {} of {}: \"{}\"",
                    i + 1,
                    groups.len(),
                    g.label
                ));
                match s.find_pattern(&g.label).map_err(e)? {
                    Some(id) => {
                        let have = s
                            .patterns()
                            .map_err(e)?
                            .into_iter()
                            .find(|p| p.id == id)
                            .map(|p| p.regexes)
                            .unwrap_or_default();
                        for r in g.regexes.iter().filter(|r| !have.contains(r)) {
                            s.add_regex(id, r)?;
                            out.patterns_added += 1;
                        }
                    }
                    None => {
                        s.add_pattern(&g.label, &g.regexes)?;
                        out.patterns_added += 1;
                    }
                }
            }
            for (i, r) in rules.iter().enumerate() {
                s.say(format!("Restoring rule {} of {}", i + 1, rules.len()));
                let mut patterns = Vec::new();
                for label in &r.patterns {
                    patterns.push(s.find_pattern(label).map_err(e)?.ok_or_else(|| {
                        format!("a rule in the backup needs the pattern \"{label}\"")
                    })?);
                }
                // The boxes name patterns by label. All of them were checked above.
                let mut ids = std::collections::HashMap::new();
                for label in rules::gives(&r.flow()).patterns {
                    if let Some(id) = s.find_pattern(&label).map_err(e)? {
                        ids.insert(label, id);
                    }
                }
                let mut want = rules::map_patterns(&r.flow(), &|label| ids.get(label).copied());
                rules::edit_adds(&mut want, &mut |category, tags| {
                    *category = category.trim().to_string();
                    *tags = tags.iter().filter_map(|t| tags::normalize(t)).collect();
                    tags.sort();
                    tags.dedup();
                });
                let found = s
                    .rules()
                    .map_err(e)?
                    .into_iter()
                    .find(|x| x.patterns == patterns && x.steps == want)
                    .map(|x| x.id);
                let id = match found {
                    Some(id) => id,
                    None => {
                        out.rules_added += 1;
                        s.add_rule(&patterns, &want)?
                    }
                };
                if !r.name.is_empty() {
                    s.set_rule_name(id, &r.name)?;
                }
                if r.off {
                    s.set_rule_off(id, true)?;
                }
            }
            for (bank, a, txns) in parsed {
                let (opening, closing) = match (txns.first(), txns.last()) {
                    (Some(f), Some(l)) => (f.balance - f.amount, l.balance),
                    _ => (0, 0),
                };
                let st = Statement {
                    customer_id: a.customer_id.clone(),
                    account_no: a.account_no.clone(),
                    opening,
                    closing,
                    txns,
                };
                let r = s.import(bank, &st, "backup").map_err(e)?;
                // Hand edits go by the same key `import` used: date, amount, balance and the
                // repeat count.
                let mut seen: std::collections::HashMap<(NaiveDate, i64, i64), i64> =
                    Default::default();
                let stored = s.stored_rows().map_err(e)?;
                for (t, data) in st.txns.iter().zip(&a.transactions) {
                    let nth = seen
                        .entry((t.date, t.amount, t.balance))
                        .and_modify(|n| *n += 1)
                        .or_insert(0);
                    if !data.edited {
                        continue;
                    }
                    let Some(id) = s.find_txn(r.account_id, t, *nth).map_err(e)? else {
                        continue;
                    };
                    let Some(row) = stored.iter().find(|x| x.id == id) else {
                        continue;
                    };
                    if !row.edited {
                        s.set_txn_category(id, data.category.as_deref())?;
                    }
                    for tag in &data.tags {
                        let tag = tags::normalize(tag).unwrap_or_default();
                        if !row.tags.contains(&tag) {
                            s.add_tag(id, &tag)?;
                            out.tags_added += 1;
                        }
                    }
                    if !row.edited {
                        // Tags the row has from rules but the backup lacks are removed.
                        for tag in row.tags.iter().filter(|t| !data.tags.contains(t)) {
                            s.remove_tag(id, tag).map_err(e)?;
                        }
                    }
                }
                out.accounts += 1;
                out.added += r.added;
                out.skipped += r.skipped;
                if !a.label.is_empty() {
                    let current = s
                        .accounts()
                        .map_err(e)?
                        .into_iter()
                        .find(|x| x.id == r.account_id)
                        .map(|x| x.label)
                        .unwrap_or_default();
                    if current.is_empty() {
                        s.set_label(r.account_id, &a.label).map_err(e)?;
                    }
                }
            }
            Ok(out)
        }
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
        let mine = s.add_pattern("Mine", &["MINE\\d+".to_string()]).unwrap();
        s.add_rule(&[mine], &Step::simple("-amt:>100", "Fun", &[]))
            .unwrap();
        let lunch = s
            .add_pattern("Lunch", &["LUNCHSPOT".to_string(), "LUNCH2".to_string()])
            .unwrap();
        s.add_rule(&[lunch], &Step::simple("", "", &["Team Lunch".to_string()]))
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
            (
                r.accounts,
                r.added,
                r.skipped,
                r.patterns_added,
                r.rules_added
            ),
            (1, 5, 0, 2, 2)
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
        assert_eq!((r.rules_added, r.tags_added, r.tag_colors_added), (0, 0, 0));
    }

    #[test]
    fn hand_edits_survive_a_round_trip_and_rules_sort_the_rest() {
        let s = sample();
        let id = s.accounts().unwrap()[0].id;
        let rows = s.txns_with_ids(id).unwrap();
        s.set_txn_category(rows[1].0, Some("Gifts")).unwrap();
        let b = s.backup(d(9)).unwrap();
        let mut fresh = Store::in_memory().unwrap();
        fresh.restore(&b).unwrap();
        let got = fresh.stored_rows().unwrap();
        assert_eq!(got[1].category.as_deref(), Some("Gifts"));
        assert!(got[1].edited && !got[0].edited);
        // "UPI/SWIGGY ..." is sorted by the built-in rule on the fresh store, not copied.
        assert_eq!(got[0].category.as_deref(), Some("Food"));
        assert_eq!(fresh.backup(d(9)).unwrap(), b);
    }

    #[test]
    fn bad_files_are_refused_and_change_nothing() {
        assert!(Backup::from_toml("hello = 1").is_err());
        assert!(
            Backup::from_toml("format = \"bahi-backup\"\nversion = 1\ncreated = \"x\"").is_err()
        );
        assert!(Backup::from_toml("format = \"other\"\nversion = 1\ncreated = \"x\"").is_err());
        assert!(
            Backup::from_toml("format = \"bahi-backup\"\nversion = 99\ncreated = \"x\"").is_err()
        );
        let mut b = sample().backup(d(9)).unwrap();
        b.pattern_groups[0].regexes[0] = "(".into();
        let mut s = Store::in_memory().unwrap();
        assert!(s.restore(&b).is_err());
        assert!(s.accounts().unwrap().is_empty());
    }

    #[test]
    fn a_rule_reads_one_label_or_a_list() {
        let one: RuleData = toml::from_str("pattern = \"Cafe\"\ncategory = \"Food\"").unwrap();
        assert_eq!(one.patterns, ["Cafe"]);
        let many: RuleData = toml::from_str("patterns = [\"Cafe\", \"Bar\"]").unwrap();
        assert_eq!(many.patterns, ["Cafe", "Bar"]);
    }
}
