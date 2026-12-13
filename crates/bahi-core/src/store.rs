//! SQLite store. Amounts are integer paise. Dates are ISO text.

use crate::{
    Statement, Txn,
    bank::Bank,
    patterns::{self, Pattern},
    tags::{self, TagRule},
};
use crate::recurring;
use chrono::NaiveDate;
use rusqlite::{Connection, params};
use std::collections::HashMap;

/// One change to one row, by row id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// `None` takes the hand-set category off, so the pattern's category shows again.
    Category(i64, Option<String>),
    AddTag(i64, String),
    RemoveTag(i64, String),
}

pub struct Store(Connection);

#[derive(Debug)]
pub enum PatternError {
    BadRegex(String),
    Db(rusqlite::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    pub bank: Bank,
    pub customer_id: String,
    pub account_no: String,
    pub label: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Import {
    pub account_id: i64,
    pub added: usize,
    pub skipped: usize,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS accounts (
    id          INTEGER PRIMARY KEY,
    bank        TEXT NOT NULL,
    customer_id TEXT NOT NULL,
    account_no  TEXT NOT NULL,
    label       TEXT NOT NULL DEFAULT '',
    UNIQUE (bank, customer_id, account_no)
);
CREATE TABLE IF NOT EXISTS txns (
    id         INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    date       TEXT NOT NULL,
    narration  TEXT NOT NULL,
    reference  TEXT NOT NULL,
    amount     INTEGER NOT NULL, -- credit positive, debit negative
    balance    INTEGER NOT NULL,
    -- Same date, amount and balance can repeat in one day (a debit, a refund, the debit again).
    -- `nth` counts the repeats, so two statements that overlap give the same key.
    nth        INTEGER NOT NULL,
    UNIQUE (account_id, date, amount, balance, nth)
);
-- A category exists on its own, so it can be empty. A pattern is in at most one category.
CREATE TABLE IF NOT EXISTS categories (
    name TEXT PRIMARY KEY
);
CREATE TABLE IF NOT EXISTS patterns (
    id       INTEGER PRIMARY KEY,
    merchant TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT '', -- '' means the pattern only adds tags
    regex    TEXT NOT NULL,
    builtin  INTEGER NOT NULL DEFAULT 0
);
-- A pattern adds any number of tags to the rows it matches. A tag needs no pattern.
CREATE TABLE IF NOT EXISTS pattern_tags (
    pattern_id INTEGER NOT NULL REFERENCES patterns(id) ON DELETE CASCADE,
    tag        TEXT NOT NULL,
    PRIMARY KEY (pattern_id, tag)
);
CREATE TABLE IF NOT EXISTS tag_colors (
    tag   TEXT PRIMARY KEY,
    color TEXT NOT NULL -- #RRGGBB
);
CREATE TABLE IF NOT EXISTS txn_tags (
    txn_id INTEGER NOT NULL REFERENCES txns(id) ON DELETE CASCADE,
    tag    TEXT NOT NULL,
    PRIMARY KEY (txn_id, tag)
);
-- A category the user set on one row by hand. It wins over the pattern's category.
CREATE TABLE IF NOT EXISTS txn_category (
    txn_id   INTEGER PRIMARY KEY REFERENCES txns(id) ON DELETE CASCADE,
    category TEXT NOT NULL
);
-- Groups for recurring charges. `pos` is the tab order.
CREATE TABLE IF NOT EXISTS recurring_groups (
    name TEXT PRIMARY KEY,
    pos  INTEGER NOT NULL
);
-- A merchant put in a group by hand. It wins over the rules.
CREATE TABLE IF NOT EXISTS recurring_assign (
    merchant TEXT PRIMARY KEY,
    grp      TEXT NOT NULL
);
-- Auto-sort rules, tried in `pos` order.
CREATE TABLE IF NOT EXISTS recurring_rules (
    id    INTEGER PRIMARY KEY,
    grp   TEXT NOT NULL,
    field TEXT NOT NULL,
    value TEXT NOT NULL,
    pos   INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS imports (
    id         INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    source     TEXT NOT NULL,
    added      INTEGER NOT NULL,
    skipped    INTEGER NOT NULL,
    at         TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);";

type Result<T> = rusqlite::Result<T>;

impl Store {
    pub fn open(path: &str) -> Result<Store> {
        let conn = Connection::open(path)?;
        // An older database is changed once and cannot go back, so keep a copy first.
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let has_data: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'accounts'",
            [],
            |r| r.get(0),
        )?;
        if version == 0 && has_data > 0 {
            let _ = std::fs::copy(path, format!("{path}.before-categories"));
        }
        Self::init(conn)
    }

    pub fn in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        let store = Store(conn);
        store.migrate()?;
        Ok(store)
    }

    /// Version 1: patterns hold built-in rules too, categories and pattern tags are tables, and a
    /// tag rule is a tag on a pattern. Runs once on a new or an older database.
    fn migrate(&self) -> Result<()> {
        let version: i64 = self.0.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version >= 1 {
            return Ok(());
        }
        let tx = self.0.unchecked_transaction()?;
        let has_col: i64 = self.0.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('patterns') WHERE name = 'builtin'",
            [],
            |r| r.get(0),
        )?;
        if has_col == 0 {
            self.0.execute_batch(
                "ALTER TABLE patterns ADD COLUMN builtin INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
        let has_rules: i64 = self.0.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'tag_rules'",
            [],
            |r| r.get(0),
        )?;
        if has_rules > 0 {
            let old: Vec<(String, String)> = {
                let mut q = self
                    .0
                    .prepare("SELECT tag, regex FROM tag_rules ORDER BY id")?;
                q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_>>()?
            };
            for (tag, regex) in old {
                // The same regex on a pattern: tag that pattern. Else a pattern that only tags.
                let id: Option<i64> = self
                    .0
                    .query_row(
                        "SELECT id FROM patterns WHERE regex = ?1 ORDER BY id",
                        [&regex],
                        |r| r.get(0),
                    )
                    .ok();
                let id = match id {
                    Some(id) => id,
                    None => {
                        self.0.execute(
                            "INSERT INTO patterns (merchant, category, regex) VALUES (?1, '', ?2)",
                            params![tag, regex],
                        )?;
                        self.0.last_insert_rowid()
                    }
                };
                self.0.execute(
                    "INSERT INTO pattern_tags (pattern_id, tag) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                    params![id, tag],
                )?;
            }
            self.0.execute_batch("DROP TABLE tag_rules;")?;
        }
        self.insert_builtins()?;
        self.0.execute_batch(
            "INSERT OR IGNORE INTO categories (name) SELECT DISTINCT category FROM patterns WHERE category <> '';
             PRAGMA user_version = 1;",
        )?;
        tx.commit()
    }

    /// Add the built-in patterns that are not stored yet. Returns how many were added.
    fn insert_builtins(&self) -> Result<usize> {
        let mut added = 0;
        for p in patterns::seed() {
            let have: i64 = self.0.query_row(
                "SELECT COUNT(*) FROM patterns WHERE merchant = ?1 AND category = ?2 AND regex = ?3",
                params![p.merchant, p.category, p.regex],
                |r| r.get(0),
            )?;
            if have == 0 {
                self.0.execute(
                    "INSERT INTO patterns (merchant, category, regex, builtin) VALUES (?1, ?2, ?3, 1)",
                    params![p.merchant, p.category, p.regex],
                )?;
                self.0.execute(
                    "INSERT OR IGNORE INTO categories (name) VALUES (?1)",
                    [&p.category],
                )?;
                added += 1;
            }
        }
        Ok(added)
    }

    /// Put back any built-in pattern that was deleted or changed. Returns how many were added.
    pub fn restore_builtins(&self) -> Result<usize> {
        self.insert_builtins()
    }

    /// Add a statement. The account is made on first use. Rows already stored are skipped.
    /// `source` is the file name, for the import log.
    pub fn import(&mut self, bank: Bank, s: &Statement, source: &str) -> Result<Import> {
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO accounts (bank, customer_id, account_no) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![bank.code(), s.customer_id, s.account_no],
        )?;
        let account_id: i64 = tx.query_row(
            "SELECT id FROM accounts WHERE bank = ?1 AND customer_id = ?2 AND account_no = ?3",
            params![bank.code(), s.customer_id, s.account_no],
            |r| r.get(0),
        )?;
        let mut added = 0;
        {
            let mut ins = tx.prepare(
                "INSERT INTO txns (account_id, date, narration, reference, amount, balance, nth)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
            )?;
            let mut seen: HashMap<(NaiveDate, i64, i64), i64> = HashMap::new();
            for t in &s.txns {
                let nth = seen
                    .entry((t.date, t.amount, t.balance))
                    .and_modify(|n| *n += 1)
                    .or_insert(0);
                added += ins.execute(params![
                    account_id,
                    t.date.to_string(),
                    t.narration,
                    t.reference,
                    t.amount,
                    t.balance,
                    *nth
                ])?;
            }
        }
        let skipped = s.txns.len() - added;
        tx.execute(
            "INSERT INTO imports (account_id, source, added, skipped) VALUES (?1, ?2, ?3, ?4)",
            params![account_id, source, added as i64, skipped as i64],
        )?;
        tx.commit()?;
        Ok(Import {
            account_id,
            added,
            skipped,
        })
    }

    /// Every pattern: the user's first, then the built-in ones, each group oldest first.
    /// This is the order in which they match.
    pub fn patterns(&self) -> Result<Vec<Pattern>> {
        let mut q = self.0.prepare(
            "SELECT id, merchant, category, regex, builtin FROM patterns ORDER BY builtin, id",
        )?;
        q.query_map([], |r| {
            Ok(Pattern {
                id: r.get(0)?,
                merchant: r.get(1)?,
                category: r.get(2)?,
                regex: r.get(3)?,
                builtin: r.get::<_, i64>(4)? != 0,
            })
        })?
        .collect()
    }

    /// A new pattern of the user's. The regex is checked first. An empty category makes a
    /// pattern that only adds tags.
    pub fn add_pattern(
        &self,
        merchant: &str,
        category: &str,
        regex: &str,
    ) -> std::result::Result<i64, PatternError> {
        patterns::validate(regex).map_err(PatternError::BadRegex)?;
        let category = category.trim();
        self.0
            .execute(
                "INSERT INTO patterns (merchant, category, regex) VALUES (?1, ?2, ?3)",
                params![merchant.trim(), category, regex],
            )
            .map_err(PatternError::Db)?;
        let id = self.0.last_insert_rowid();
        self.keep_category(category).map_err(PatternError::Db)?;
        Ok(id)
    }

    /// Change a pattern. A built-in pattern that is changed becomes the user's.
    pub fn update_pattern(
        &self,
        id: i64,
        merchant: &str,
        category: &str,
        regex: &str,
    ) -> std::result::Result<(), PatternError> {
        patterns::validate(regex).map_err(PatternError::BadRegex)?;
        let category = category.trim();
        self.0
            .execute(
                "UPDATE patterns SET merchant = ?2, category = ?3, regex = ?4, builtin = 0 WHERE id = ?1",
                params![id, merchant.trim(), category, regex],
            )
            .map_err(PatternError::Db)?;
        self.keep_category(category).map_err(PatternError::Db)
    }

    /// Put a pattern in a category, or in none with an empty name. This moves it out of its old
    /// category. A built-in pattern that moves becomes the user's.
    pub fn set_pattern_category(&self, id: i64, category: &str) -> Result<()> {
        let category = category.trim();
        self.0.execute(
            "UPDATE patterns SET category = ?2, builtin = 0 WHERE id = ?1",
            params![id, category],
        )?;
        self.keep_category(category)
    }

    /// Its tag links go with it.
    pub fn delete_pattern(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM patterns WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The category row for a name, made when missing. An empty name is no category.
    fn keep_category(&self, name: &str) -> Result<()> {
        if !name.is_empty() {
            self.0.execute(
                "INSERT OR IGNORE INTO categories (name) VALUES (?1)",
                [name],
            )?;
        }
        Ok(())
    }

    /// Every category with the number of patterns in it, by name.
    pub fn categories(&self) -> Result<Vec<(String, usize)>> {
        let mut q = self.0.prepare(
            "SELECT c.name, COUNT(p.id) FROM categories c LEFT JOIN patterns p ON p.category = c.name
             GROUP BY c.name ORDER BY c.name COLLATE NOCASE",
        )?;
        q.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?
            .collect()
    }

    pub fn add_category(&self, name: &str) -> std::result::Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A category needs a name.".into());
        }
        let n: i64 = self
            .0
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE name = ?1",
                [name],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if n > 0 {
            return Err(format!("The category \"{name}\" exists already."));
        }
        self.keep_category(name).map_err(|e| e.to_string())
    }

    /// Its patterns move with the name. The new name must be free.
    pub fn rename_category(&self, old: &str, new: &str) -> std::result::Result<(), String> {
        let new = new.trim();
        if new.is_empty() {
            return Err("A category needs a name.".into());
        }
        if new == old {
            return Ok(());
        }
        let taken: i64 = self
            .0
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE name = ?1",
                [new],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if taken > 0 {
            return Err(format!("The category \"{new}\" exists already."));
        }
        let e = |e: rusqlite::Error| e.to_string();
        self.0
            .execute(
                "UPDATE categories SET name = ?2 WHERE name = ?1",
                params![old, new],
            )
            .map_err(e)?;
        self.0
            .execute(
                "UPDATE patterns SET category = ?2 WHERE category = ?1",
                params![old, new],
            )
            .map_err(e)?;
        self.0
            .execute(
                "UPDATE txn_category SET category = ?2 WHERE category = ?1",
                params![old, new],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The category and its patterns go. Returns how many patterns went.
    pub fn delete_category(&self, name: &str) -> Result<usize> {
        let n = self
            .0
            .execute("DELETE FROM patterns WHERE category = ?1", [name])?;
        self.0
            .execute("DELETE FROM txn_category WHERE category = ?1", [name])?;
        self.0
            .execute("DELETE FROM categories WHERE name = ?1", [name])?;
        Ok(n)
    }

    /// Apply a batch of row edits in one transaction: all of them, or none.
    pub fn apply_edits(&self, edits: &[Edit]) -> std::result::Result<(), String> {
        let tx = self.0.unchecked_transaction().map_err(|e| e.to_string())?;
        for e in edits {
            match e {
                Edit::Category(id, c) => self.set_txn_category(*id, c.as_deref())?,
                Edit::AddTag(id, g) => self.add_tag(*id, g)?,
                Edit::RemoveTag(id, g) => self.remove_tag(*id, g).map_err(|e| e.to_string())?,
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// Recurring groups in tab order.
    pub fn rec_groups(&self) -> Result<Vec<String>> {
        let mut q = self.0.prepare("SELECT name FROM recurring_groups ORDER BY pos, name")?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    /// Make a group at the end of the tabs. It must be new.
    pub fn add_rec_group(&self, name: &str) -> std::result::Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A group needs a name.".into());
        }
        if self.rec_groups().map_err(|e| e.to_string())?.iter().any(|g| g.eq_ignore_ascii_case(name)) {
            return Err(format!("The group \"{name}\" exists already."));
        }
        self.0
            .execute(
                "INSERT INTO recurring_groups (name, pos) VALUES (?1, (SELECT COALESCE(MAX(pos), 0) + 1 FROM recurring_groups))",
                [name],
            )
            .map_err(|e| e.to_string())?;
        Ok(name.to_string())
    }

    /// The new name must be free. Hand picks and rules follow the name.
    pub fn rename_rec_group(&self, old: &str, new: &str) -> std::result::Result<(), String> {
        let new = new.trim();
        if new == old {
            return Ok(());
        }
        if new.is_empty() {
            return Err("A group needs a name.".into());
        }
        if self.rec_groups().map_err(|e| e.to_string())?.iter().any(|g| g.eq_ignore_ascii_case(new)) {
            return Err(format!("The group \"{new}\" exists already."));
        }
        let e = |e: rusqlite::Error| e.to_string();
        for sql in [
            "UPDATE recurring_groups SET name = ?2 WHERE name = ?1",
            "UPDATE recurring_assign SET grp = ?2 WHERE grp = ?1",
            "UPDATE recurring_rules SET grp = ?2 WHERE grp = ?1",
        ] {
            self.0.execute(sql, params![old, new]).map_err(e)?;
        }
        Ok(())
    }

    /// The group, the hand picks into it and the rules that point at it go. The charges stay, ungrouped.
    pub fn delete_rec_group(&self, name: &str) -> Result<()> {
        for sql in [
            "DELETE FROM recurring_assign WHERE grp = ?1",
            "DELETE FROM recurring_rules WHERE grp = ?1",
            "DELETE FROM recurring_groups WHERE name = ?1",
        ] {
            self.0.execute(sql, [name])?;
        }
        Ok(())
    }

    /// Merchants put in a group by hand.
    pub fn rec_assign(&self) -> Result<HashMap<String, String>> {
        let mut q = self.0.prepare("SELECT merchant, grp FROM recurring_assign")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Put a merchant in a group by hand, or `None` to let the rules decide again.
    pub fn set_rec_assign(&self, merchant: &str, group: Option<&str>) -> std::result::Result<(), String> {
        let e = |e: rusqlite::Error| e.to_string();
        match group.map(str::trim).filter(|g| !g.is_empty()) {
            Some(g) => {
                let g = match self.rec_groups().map_err(e)?.into_iter().find(|x| x.eq_ignore_ascii_case(g)) {
                    Some(existing) => existing,
                    None => self.add_rec_group(g)?,
                };
                self.0
                    .execute(
                        "INSERT INTO recurring_assign (merchant, grp) VALUES (?1, ?2)
                         ON CONFLICT(merchant) DO UPDATE SET grp = excluded.grp",
                        params![merchant, g],
                    )
                    .map_err(e)?;
            }
            None => {
                self.0.execute("DELETE FROM recurring_assign WHERE merchant = ?1", [merchant]).map_err(e)?;
            }
        }
        Ok(())
    }

    /// Auto-sort rules in the order they are tried.
    pub fn rec_rules(&self) -> Result<Vec<recurring::Rule>> {
        let mut q = self.0.prepare("SELECT id, grp, field, value FROM recurring_rules ORDER BY pos, id")?;
        let rows = q.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, group, field, value) = r?;
            if let Some(field) = recurring::RuleField::from_code(&field) {
                out.push(recurring::Rule { id, group, field, value });
            }
        }
        Ok(out)
    }

    /// Add a rule at the end. The value is checked, and the group is made if it is new.
    pub fn add_rec_rule(&self, group: &str, field: recurring::RuleField, value: &str) -> std::result::Result<i64, String> {
        let value = recurring::check_rule_value(field, value)?;
        let e = |e: rusqlite::Error| e.to_string();
        let group = match self.rec_groups().map_err(e)?.into_iter().find(|x| x.eq_ignore_ascii_case(group.trim())) {
            Some(existing) => existing,
            None => self.add_rec_group(group)?,
        };
        self.0
            .execute(
                "INSERT INTO recurring_rules (grp, field, value, pos) VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(pos), 0) + 1 FROM recurring_rules))",
                params![group, field.code(), value],
            )
            .map_err(e)?;
        Ok(self.0.last_insert_rowid())
    }

    /// Change a rule and keep its place in the order.
    pub fn update_rec_rule(&self, id: i64, group: &str, field: recurring::RuleField, value: &str) -> std::result::Result<(), String> {
        let value = recurring::check_rule_value(field, value)?;
        let e = |e: rusqlite::Error| e.to_string();
        let group = match self.rec_groups().map_err(e)?.into_iter().find(|x| x.eq_ignore_ascii_case(group.trim())) {
            Some(existing) => existing,
            None => self.add_rec_group(group)?,
        };
        self.0
            .execute("UPDATE recurring_rules SET grp = ?2, field = ?3, value = ?4 WHERE id = ?1", params![id, group, field.code(), value])
            .map_err(e)?;
        Ok(())
    }

    pub fn delete_rec_rule(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM recurring_rules WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Move a rule one place earlier (`up`) or later in the order the rules are tried.
    pub fn move_rec_rule(&self, id: i64, up: bool) -> Result<()> {
        let rules = self.rec_rules()?;
        let Some(i) = rules.iter().position(|r| r.id == id) else {
            return Ok(());
        };
        let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|&j| j < rules.len()) };
        let Some(j) = j else {
            return Ok(());
        };
        // Write the whole order, so equal positions cannot swap back.
        let mut order: Vec<i64> = rules.iter().map(|r| r.id).collect();
        order.swap(i, j);
        for (pos, id) in order.into_iter().enumerate() {
            self.0.execute("UPDATE recurring_rules SET pos = ?2 WHERE id = ?1", params![id, pos as i64])?;
        }
        Ok(())
    }

    /// Categories set by hand on single rows, by row id.
    pub fn manual_categories(&self) -> Result<HashMap<i64, String>> {
        let mut q = self.0.prepare("SELECT txn_id, category FROM txn_category")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Set the category of one row by hand, and make the category if it is new.
    /// `None` takes the hand-set category away, so the pattern's category shows again.
    pub fn set_txn_category(&self, txn_id: i64, category: Option<&str>) -> std::result::Result<(), String> {
        let e = |e: rusqlite::Error| e.to_string();
        match category.map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => {
                self.keep_category(c).map_err(e)?;
                self.0
                    .execute(
                        "INSERT INTO txn_category (txn_id, category) VALUES (?1, ?2)
                         ON CONFLICT(txn_id) DO UPDATE SET category = excluded.category",
                        params![txn_id, c],
                    )
                    .map_err(e)?;
            }
            None => {
                self.0
                    .execute("DELETE FROM txn_category WHERE txn_id = ?1", [txn_id])
                    .map_err(e)?;
            }
        }
        Ok(())
    }

    /// Tags each pattern adds, by pattern id.
    pub fn pattern_tags(&self) -> Result<HashMap<i64, Vec<String>>> {
        let mut q = self
            .0
            .prepare("SELECT pattern_id, tag FROM pattern_tags ORDER BY tag")?;
        let mut m: HashMap<i64, Vec<String>> = HashMap::new();
        for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, tag) = r?;
            m.entry(id).or_default().push(tag);
        }
        Ok(m)
    }

    /// The tags a pattern adds are exactly `tags`. Every tag is checked before any change.
    pub fn set_pattern_tags(&self, id: i64, tags: &[String]) -> std::result::Result<(), String> {
        let mut clean = Vec::new();
        for t in tags {
            let n = tags::normalize(t).ok_or_else(|| {
                format!(
                    "\"{}\" is not a tag. A tag is 1 to {} characters.",
                    t.trim(),
                    tags::MAX_LEN
                )
            })?;
            if !clean.contains(&n) {
                clean.push(n);
            }
        }
        let e = |e: rusqlite::Error| e.to_string();
        self.0
            .execute("DELETE FROM pattern_tags WHERE pattern_id = ?1", [id])
            .map_err(e)?;
        for t in &clean {
            self.0
                .execute(
                    "INSERT INTO pattern_tags (pattern_id, tag) VALUES (?1, ?2)",
                    params![id, t],
                )
                .map_err(e)?;
            self.ensure_color(t).map_err(e)?;
        }
        Ok(())
    }

    /// The patterns that add `tag`, by pattern id.
    pub fn patterns_of_tag(&self, tag: &str) -> Result<Vec<i64>> {
        let mut q = self
            .0
            .prepare("SELECT pattern_id FROM pattern_tags WHERE tag = ?1 ORDER BY pattern_id")?;
        q.query_map([tag], |r| r.get(0))?.collect()
    }

    /// The tag is added by exactly these patterns. Other tags of each pattern stay.
    pub fn set_tag_patterns(&self, tag: &str, ids: &[i64]) -> std::result::Result<(), String> {
        let e = |e: rusqlite::Error| e.to_string();
        let tag = tags::normalize(tag)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        self.0
            .execute("DELETE FROM pattern_tags WHERE tag = ?1", [&tag])
            .map_err(e)?;
        for id in ids {
            self.0
                .execute(
                    "INSERT INTO pattern_tags (pattern_id, tag) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                    params![id, tag],
                )
                .map_err(e)?;
        }
        self.ensure_color(&tag).map_err(e)
    }

    /// Make a tag. It needs no pattern and no row. `color` is "#RRGGBB"; none picks the next preset.
    pub fn create_tag(
        &self,
        tag: &str,
        color: Option<&str>,
    ) -> std::result::Result<String, String> {
        let tag = tags::normalize(tag)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        match color {
            Some(c) => self.set_tag_color(&tag, c)?,
            None => self.ensure_color(&tag).map_err(|e| e.to_string())?,
        }
        Ok(tag)
    }

    /// Rename a tag everywhere. If the new name is already a tag the two merge.
    pub fn rename_tag(&self, old: &str, new: &str) -> std::result::Result<(), String> {
        let new = tags::normalize(new)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        if new == old {
            return Ok(());
        }
        let e = |e: rusqlite::Error| e.to_string();
        self.0
            .execute(
                "UPDATE OR IGNORE txn_tags SET tag = ?2 WHERE tag = ?1",
                params![old, new],
            )
            .map_err(e)?;
        self.0
            .execute("DELETE FROM txn_tags WHERE tag = ?1", [old])
            .map_err(e)?;
        self.0
            .execute(
                "UPDATE OR IGNORE pattern_tags SET tag = ?2 WHERE tag = ?1",
                params![old, new],
            )
            .map_err(e)?;
        self.0
            .execute("DELETE FROM pattern_tags WHERE tag = ?1", [old])
            .map_err(e)?;
        // The new name keeps its color if it has one.
        self.0
            .execute(
                "UPDATE OR IGNORE tag_colors SET tag = ?2 WHERE tag = ?1",
                params![old, new],
            )
            .map_err(e)?;
        self.0
            .execute("DELETE FROM tag_colors WHERE tag = ?1", [old])
            .map_err(e)?;
        self.ensure_color(&new).map_err(e)
    }

    /// The tag leaves every row, every pattern and the color list.
    pub fn delete_tag(&self, tag: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM txn_tags WHERE tag = ?1", [tag])?;
        self.0
            .execute("DELETE FROM pattern_tags WHERE tag = ?1", [tag])?;
        self.0
            .execute("DELETE FROM tag_colors WHERE tag = ?1", [tag])?;
        Ok(())
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut q = self.0.prepare("SELECT id, bank, customer_id, account_no, label FROM accounts ORDER BY bank, customer_id, account_no")?;
        q.query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                bank: Bank::from_code(&r.get::<_, String>(1)?)
                    .ok_or(rusqlite::Error::InvalidQuery)?,
                customer_id: r.get(2)?,
                account_no: r.get(3)?,
                label: r.get(4)?,
            })
        })?
        .collect()
    }

    pub fn set_label(&self, account_id: i64, label: &str) -> Result<()> {
        self.0.execute(
            "UPDATE accounts SET label = ?2 WHERE id = ?1",
            params![account_id, label],
        )?;
        Ok(())
    }

    /// The same rows as `txns`, each with its database id (tags are kept by id).
    pub fn txns_with_ids(&self, account_id: i64) -> Result<Vec<(i64, Txn)>> {
        let mut q = self.0.prepare(
            "SELECT id, date, narration, reference, amount, balance FROM txns WHERE account_id = ?1 ORDER BY date, id",
        )?;
        q.query_map([account_id], |r| {
            let date: String = r.get(1)?;
            Ok((
                r.get(0)?,
                Txn {
                    date: NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    narration: r.get(2)?,
                    reference: r.get(3)?,
                    amount: r.get(4)?,
                    balance: r.get(5)?,
                },
            ))
        })?
        .collect()
    }

    /// The id of a row, by the key that makes a row unique inside its account.
    pub(crate) fn find_txn(&self, account_id: i64, t: &Txn, nth: i64) -> Result<Option<i64>> {
        match self.0.query_row(
            "SELECT id FROM txns WHERE account_id = ?1 AND date = ?2 AND amount = ?3 AND balance = ?4 AND nth = ?5",
            params![account_id, t.date.to_string(), t.amount, t.balance, nth],
            |r| r.get(0),
        ) {
            Ok(id) => Ok(Some(id)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Tags added by hand, by row id. Tags from rules are not stored.
    pub fn manual_tags(&self) -> Result<HashMap<i64, Vec<String>>> {
        let mut q = self
            .0
            .prepare("SELECT txn_id, tag FROM txn_tags ORDER BY tag")?;
        let mut m: HashMap<i64, Vec<String>> = HashMap::new();
        for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, tag) = r?;
            m.entry(id).or_default().push(tag);
        }
        Ok(m)
    }

    /// Add a tag to a row. The tag is cleaned first. A tag the row has already is not added twice.
    pub fn add_tag(&self, txn_id: i64, tag: &str) -> std::result::Result<(), String> {
        let tag = tags::normalize(tag)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        self.0
            .execute(
                "INSERT INTO txn_tags (txn_id, tag) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                params![txn_id, tag],
            )
            .map_err(|e| e.to_string())?;
        self.ensure_color(&tag).map_err(|e| e.to_string())
    }

    /// A tag with no color gets the next unused preset, so a new tag is never plain.
    /// The user can change it.
    fn ensure_color(&self, tag: &str) -> Result<()> {
        let colors = self.tag_colors()?;
        if !colors.contains_key(tag) {
            let used: Vec<String> = colors.into_values().collect();
            self.0.execute(
                "INSERT INTO tag_colors (tag, color) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                params![tag, tags::suggest_color(&used)],
            )?;
        }
        Ok(())
    }

    pub fn remove_tag(&self, txn_id: i64, tag: &str) -> Result<()> {
        self.0.execute(
            "DELETE FROM txn_tags WHERE txn_id = ?1 AND tag = ?2",
            params![txn_id, tag],
        )?;
        Ok(())
    }

    /// Color of each tag that has one, as "#RRGGBB".
    pub fn tag_colors(&self) -> Result<HashMap<String, String>> {
        let mut q = self.0.prepare("SELECT tag, color FROM tag_colors")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Give a tag a color. The color replaces an earlier one.
    pub fn set_tag_color(&self, tag: &str, color: &str) -> std::result::Result<(), String> {
        let tag = tags::normalize(tag).ok_or("That is not a tag.")?;
        let color = tags::hex(tags::parse_color(color).ok_or("A color looks like #F4623A.")?);
        self.0
            .execute(
                "INSERT INTO tag_colors (tag, color) VALUES (?1, ?2) ON CONFLICT (tag) DO UPDATE SET color = ?2",
                params![tag, color],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn clear_tag_color(&self, tag: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM tag_colors WHERE tag = ?1", [tag])?;
        Ok(())
    }

    /// One rule for each tag of each pattern: the tag and the pattern's regex. `id` is the pattern's.
    pub fn tag_rules(&self) -> Result<Vec<TagRule>> {
        let mut q = self.0.prepare(
            "SELECT p.id, t.tag, p.regex FROM pattern_tags t JOIN patterns p ON p.id = t.pattern_id ORDER BY p.id, t.tag",
        )?;
        q.query_map([], |r| {
            Ok(TagRule {
                id: r.get(0)?,
                tag: r.get(1)?,
                regex: r.get(2)?,
            })
        })?
        .collect()
    }

    /// Rows in date order. Rows of one day keep the order in which they were stored.
    pub fn txns(&self, account_id: i64) -> Result<Vec<Txn>> {
        let mut q = self.0.prepare(
            "SELECT date, narration, reference, amount, balance FROM txns WHERE account_id = ?1 ORDER BY date, id",
        )?;
        q.query_map([account_id], |r| {
            let date: String = r.get(0)?;
            Ok(Txn {
                date: NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                narration: r.get(1)?,
                reference: r.get(2)?,
                amount: r.get(3)?,
                balance: r.get(4)?,
            })
        })?
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn txn(day: u32, amount: i64, balance: i64) -> Txn {
        Txn {
            date: NaiveDate::from_ymd_opt(2026, 1, day).unwrap(),
            narration: format!("n{day}"),
            reference: String::new(),
            amount,
            balance,
        }
    }

    fn statement(txns: Vec<Txn>) -> Statement {
        Statement {
            customer_id: "C1".into(),
            account_no: "A1".into(),
            opening: 1000,
            closing: 0,
            txns,
        }
    }

    #[test]
    fn overlapping_import_adds_only_new_rows() {
        let mut st = Store::in_memory().unwrap();
        let month = statement(vec![txn(1, -100, 900), txn(2, 50, 950)]);
        let year = statement(vec![txn(1, -100, 900), txn(2, 50, 950), txn(3, -25, 925)]);
        let a = st.import(Bank::Axis, &month, "m.pdf").unwrap();
        assert_eq!((a.added, a.skipped), (2, 0));
        let b = st.import(Bank::Axis, &year, "y.pdf").unwrap();
        assert_eq!((b.added, b.skipped), (1, 2));
        assert_eq!(a.account_id, b.account_id);
        assert_eq!(st.txns(a.account_id).unwrap().len(), 3);
    }

    /// A year of rows with a debit, refund, debit pattern (one repeated key) on each month's last day.
    fn year_rows() -> Vec<Txn> {
        let mut rows = Vec::new();
        let mut balance = 100_000;
        for m in 1..=12u32 {
            for (d, amount) in [(3, -500), (15, 2_000), (20, -750)] {
                balance += amount;
                rows.push(Txn {
                    date: NaiveDate::from_ymd_opt(2026, m, d).unwrap(),
                    narration: format!("m{m}d{d}"),
                    reference: String::new(),
                    amount,
                    balance,
                });
            }
            let last = NaiveDate::from_ymd_opt(2026, m, 28).unwrap();
            for amount in [-100, 100, -100] {
                balance += amount;
                rows.push(Txn { date: last, narration: format!("m{m}x{amount}"), reference: String::new(), amount, balance });
            }
        }
        rows
    }

    #[test]
    fn yearly_and_monthly_statements_in_any_order_give_the_same_rows() {
        use chrono::Datelike;
        let rows = year_rows();
        let month = |m: u32| -> Vec<Txn> {
            rows.iter().filter(|t| t.date.month() == m).cloned().collect()
        };
        let all: Vec<_> = rows.iter().map(|t| (t.date, t.amount, t.balance)).collect();
        // Monthly first, then the year; the year first, then the months; the months newest first.
        let orders: [Vec<Option<u32>>; 3] = [
            (1..=12).map(Some).chain([None]).collect(),
            [None].into_iter().chain((1..=12).map(Some)).collect(),
            (1..=12).rev().map(Some).chain([None]).collect(),
        ];
        for order in orders {
            let mut st = Store::in_memory().unwrap();
            let mut id = 0;
            for step in order {
                let txns = step.map_or_else(|| rows.clone(), month);
                id = st.import(Bank::Hdfc, &statement(txns), "x").unwrap().account_id;
            }
            let got: Vec<_> = st.txns(id).unwrap().iter().map(|t| (t.date, t.amount, t.balance)).collect();
            assert_eq!(got.len(), all.len(), "no row lost or doubled");
            let mut want = all.clone();
            want.sort_by_key(|r| r.0); // the store orders by date, then by arrival
            let mut have = got.clone();
            have.sort();
            want.sort();
            assert_eq!(have, want);
        }
    }

    #[test]
    fn repeated_date_amount_balance_rows_all_stay() {
        // Debit, refund, debit again on one day: the first and third rows share a key.
        let mut st = Store::in_memory().unwrap();
        let s = statement(vec![
            txn(1, -100, 900),
            txn(1, 100, 1000),
            txn(1, -100, 900),
        ]);
        assert_eq!(st.import(Bank::Axis, &s, "a").unwrap().added, 3);
        assert_eq!(st.import(Bank::Axis, &s, "a").unwrap().added, 0);
    }

    #[test]
    fn same_day_same_amount_rows_both_stay() {
        let mut st = Store::in_memory().unwrap();
        let s = statement(vec![txn(1, -100, 900), txn(1, -100, 800)]);
        assert_eq!(st.import(Bank::Hdfc, &s, "a").unwrap().added, 2);
    }

    #[test]
    fn same_customer_id_in_two_banks_is_two_accounts() {
        let mut st = Store::in_memory().unwrap();
        let s = statement(vec![txn(1, -100, 900)]);
        st.import(Bank::Hdfc, &s, "a").unwrap();
        st.import(Bank::Axis, &s, "b").unwrap();
        assert_eq!(st.accounts().unwrap().len(), 2);
    }

    #[test]
    fn user_patterns_are_stored_and_checked() {
        let st = Store::in_memory().unwrap();
        assert!(matches!(
            st.add_pattern("X", "Y", "(bad"),
            Err(PatternError::BadRegex(_))
        ));
        let built_in = st.patterns().unwrap().len();
        assert_eq!(built_in, patterns::seed().len());
        let id = st.add_pattern("My landlord", "Rent", "JANESMITH").unwrap();
        let all = st.patterns().unwrap();
        assert_eq!(all.len(), built_in + 1);
        // The user's pattern is first, so it wins over a built-in one.
        assert_eq!(all[0].id, id);
        let c = patterns::Categorizer::from_all(&all).unwrap();
        assert_eq!(c.categorize("UPI-JANE SMITH").unwrap().category, "Rent");
        st.delete_pattern(id).unwrap();
        assert_eq!(st.patterns().unwrap().len(), built_in);
    }

    #[test]
    fn pattern_update_and_built_in_become_the_users() {
        let st = Store::in_memory().unwrap();
        let first = st
            .patterns()
            .unwrap()
            .into_iter()
            .find(|p| p.builtin)
            .unwrap();
        st.update_pattern(first.id, "Renamed", "Other", &first.regex)
            .unwrap();
        let p = st
            .patterns()
            .unwrap()
            .into_iter()
            .find(|p| p.id == first.id)
            .unwrap();
        assert_eq!(
            (p.merchant.as_str(), p.category.as_str(), p.builtin),
            ("Renamed", "Other", false)
        );
        assert!(st.categories().unwrap().iter().any(|c| c.0 == "Other"));
        assert!(matches!(
            st.update_pattern(first.id, "X", "Y", "(bad"),
            Err(PatternError::BadRegex(_))
        ));
        // Restore puts the original back and leaves the edit.
        assert_eq!(st.restore_builtins().unwrap(), 1);
        assert_eq!(st.restore_builtins().unwrap(), 0);
    }

    #[test]
    fn categories_have_their_own_life() {
        let st = Store::in_memory().unwrap();
        st.add_category("Pets").unwrap();
        assert!(st.add_category("Pets").is_err());
        assert!(st.add_category("  ").is_err());
        let count = |name: &str| {
            st.categories()
                .unwrap()
                .into_iter()
                .find(|c| c.0 == name)
                .map(|c| c.1)
        };
        assert_eq!(count("Pets"), Some(0));
        st.add_pattern("Vet", "Pets", "VETCLINIC").unwrap();
        assert_eq!(count("Pets"), Some(1));
        let vet = st
            .patterns()
            .unwrap()
            .into_iter()
            .find(|p| p.regex == "VETCLINIC")
            .unwrap()
            .id;
        let other = st.add_pattern("Pound", "Food", "POUNDX").unwrap();
        st.set_pattern_category(other, "Pets").unwrap();
        assert_eq!(count("Pets"), Some(2));
        st.set_pattern_category(other, "").unwrap();
        assert_eq!(count("Pets"), Some(1));
        assert!(
            st.patterns()
                .unwrap()
                .iter()
                .any(|p| p.id == other && p.category.is_empty())
        );
        let _ = vet;
        st.rename_category("Pets", "Animals").unwrap();
        assert_eq!((count("Pets"), count("Animals")), (None, Some(1)));
        assert!(
            st.rename_category("Animals", "Food").is_err(),
            "a built-in name is taken"
        );
        assert_eq!(st.delete_category("Animals").unwrap(), 1);
        assert_eq!(count("Animals"), None);
        assert!(
            st.patterns()
                .unwrap()
                .iter()
                .all(|p| p.regex != "VETCLINIC")
        );
    }

    #[test]
    fn recurring_groups_hand_picks_and_rules() {
        use crate::recurring::RuleField;
        let st = Store::in_memory().unwrap();
        st.add_rec_group("Bills").unwrap();
        assert!(st.add_rec_group("bills").is_err(), "names are unique, ignoring case");
        st.set_rec_assign("Netflix", Some("Fun")).unwrap(); // makes the group
        assert_eq!(st.rec_groups().unwrap(), vec!["Bills", "Fun"]);
        let a = st.add_rec_rule("Bills", RuleField::Merchant, " power ").unwrap();
        let b = st.add_rec_rule("Fun", RuleField::Cadence, "weekly").unwrap();
        assert!(st.add_rec_rule("Fun", RuleField::AmountOver, "abc").is_err());
        st.move_rec_rule(b, true).unwrap();
        assert_eq!(st.rec_rules().unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), vec![b, a]);
        assert_eq!(st.rec_rules().unwrap()[1].value, "power");
        st.update_rec_rule(a, "Bills", RuleField::Merchant, "electric").unwrap();
        assert_eq!(st.rec_rules().unwrap()[1].value, "electric");
        assert!(st.update_rec_rule(a, "Bills", RuleField::Cadence, "yearly").is_err());
        st.rename_rec_group("Fun", "Streaming").unwrap();
        assert_eq!(st.rec_assign().unwrap()["Netflix"], "Streaming");
        assert_eq!(st.rec_rules().unwrap()[0].group, "Streaming");
        st.delete_rec_group("Streaming").unwrap();
        assert!(st.rec_assign().unwrap().is_empty());
        assert_eq!(st.rec_rules().unwrap().len(), 1);
        st.set_rec_assign("X", None).unwrap();
    }

    #[test]
    fn a_batch_of_edits_is_all_or_nothing() {
        let st = Store::in_memory().unwrap();
        st.0.execute_batch(
            "INSERT INTO accounts (id, bank, customer_id, account_no) VALUES (1, 'hdfc', 'c', 'n');
             INSERT INTO txns (id, account_id, date, narration, reference, amount, balance, nth)
             VALUES (7, 1, '2026-01-01', 'X', '', -100, 900, 0);",
        )
        .unwrap();
        st.apply_edits(&[Edit::Category(7, Some("Gifts".into())), Edit::AddTag(7, "Q1".into())])
            .unwrap();
        assert_eq!(st.manual_categories().unwrap()[&7], "Gifts");
        assert_eq!(st.manual_tags().unwrap()[&7], vec!["Q1"]);
        // The second edit fails (a blank tag), so the first must not stay.
        assert!(st.apply_edits(&[Edit::Category(7, Some("Other".into())), Edit::AddTag(7, " ".into())]).is_err());
        assert_eq!(st.manual_categories().unwrap()[&7], "Gifts");
    }

    #[test]
    fn a_row_category_set_by_hand_follows_renames_and_deletes() {
        let st = Store::in_memory().unwrap();
        st.0.execute_batch(
            "INSERT INTO accounts (id, bank, customer_id, account_no) VALUES (1, 'hdfc', 'c', 'n');
             INSERT INTO txns (id, account_id, date, narration, reference, amount, balance, nth)
             VALUES (7, 1, '2026-01-01', 'X', '', -100, 900, 0);",
        )
        .unwrap();
        st.set_txn_category(7, Some(" Gifts ")).unwrap();
        assert_eq!(st.manual_categories().unwrap()[&7], "Gifts");
        assert!(st.categories().unwrap().iter().any(|c| c.0 == "Gifts"));
        st.rename_category("Gifts", "Presents").unwrap();
        assert_eq!(st.manual_categories().unwrap()[&7], "Presents");
        st.set_txn_category(7, None).unwrap();
        assert!(st.manual_categories().unwrap().is_empty());
        st.set_txn_category(7, Some("Presents")).unwrap();
        st.delete_category("Presents").unwrap();
        assert!(st.manual_categories().unwrap().is_empty());
    }

    #[test]
    fn patterns_add_tags_and_tags_need_no_pattern() {
        let st = Store::in_memory().unwrap();
        let a = st.add_pattern("Lunch", "", "LUNCHSPOT").unwrap();
        let b = st.add_pattern("Cafe", "Food", "CAFEX").unwrap();
        st.set_pattern_tags(a, &["Team Lunch".into(), "work".into(), "work".into()])
            .unwrap();
        st.set_pattern_tags(b, &["work".into()]).unwrap();
        assert_eq!(st.pattern_tags().unwrap()[&a], vec!["Team Lunch", "work"]);
        assert_eq!(st.patterns_of_tag("work").unwrap(), vec![a, b]);
        assert_eq!(st.tag_rules().unwrap().len(), 3);
        assert!(st.set_pattern_tags(a, &["   ".into()]).is_err());
        // A pattern with no category does not categorize.
        let c = patterns::Categorizer::from_all(&st.patterns().unwrap()).unwrap();
        assert!(c.categorize("LUNCHSPOT").is_none());
        assert_eq!(c.categorize("CAFEX").unwrap().category, "Food");
        // Deleting a pattern drops its links, not the tag.
        st.delete_pattern(a).unwrap();
        assert_eq!(st.patterns_of_tag("Team Lunch").unwrap(), Vec::<i64>::new());
        assert!(st.tag_colors().unwrap().contains_key("Team Lunch"));
        // A tag with no pattern and no row.
        st.create_tag("Solo", Some("#112233")).unwrap();
        assert_eq!(st.tag_colors().unwrap()["Solo"], "#112233");
        st.rename_tag("work", "job").unwrap();
        assert_eq!(st.patterns_of_tag("job").unwrap(), vec![b]);
        assert!(!st.tag_colors().unwrap().contains_key("work"));
        st.delete_tag("job").unwrap();
        assert!(st.pattern_tags().unwrap().is_empty());
    }

    #[test]
    fn an_older_database_moves_to_the_new_model() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE patterns (id INTEGER PRIMARY KEY, merchant TEXT NOT NULL, category TEXT NOT NULL, regex TEXT NOT NULL);
             CREATE TABLE tag_rules (id INTEGER PRIMARY KEY, tag TEXT NOT NULL, regex TEXT NOT NULL);
             INSERT INTO patterns (merchant, category, regex) VALUES ('Dik', 'Family', 'DIKSHAW');
             INSERT INTO tag_rules (tag, regex) VALUES ('mom', 'DIKSHAW'), ('club', 'CLUBX');",
        )
        .unwrap();
        let st = Store::init(conn).unwrap();
        let all = st.patterns().unwrap();
        assert_eq!(all.len(), patterns::seed().len() + 2);
        let dik = all.iter().find(|p| p.regex == "DIKSHAW").unwrap();
        let club = all.iter().find(|p| p.regex == "CLUBX").unwrap();
        assert_eq!(
            (dik.category.as_str(), club.category.as_str()),
            ("Family", "")
        );
        let links = st.pattern_tags().unwrap();
        assert_eq!(
            (&links[&dik.id], &links[&club.id]),
            (&vec!["mom".to_string()], &vec!["club".to_string()])
        );
        assert!(st.categories().unwrap().iter().any(|c| c.0 == "Family"));
        // Opening it again changes nothing.
        assert_eq!(st.patterns().unwrap().len(), all.len());
    }

    #[test]
    fn label_can_change() {
        let mut st = Store::in_memory().unwrap();
        let i = st.import(Bank::Idfc, &statement(vec![]), "a").unwrap();
        st.set_label(i.account_id, "Salary").unwrap();
        assert_eq!(st.accounts().unwrap()[0].label, "Salary");
    }

    /// Run: BAHI_PDFS="a.pdf,b.pdf" BAHI_PW=<password> cargo test -- --ignored
    #[test]
    #[ignore]
    fn real_files_import_twice() {
        let pw = std::env::var("BAHI_PW").ok();
        let mut st = Store::in_memory().unwrap();
        for f in std::env::var("BAHI_PDFS").unwrap().split(',') {
            let text = crate::pdf::to_text(f, pw.as_deref())
                .or_else(|_| crate::pdf::to_text(f, None))
                .unwrap();
            let (bank, s) = crate::bank::parse_any(&text).unwrap();
            let first = st.import(bank, &s, f).unwrap();
            let again = st.import(bank, &s, f).unwrap();
            eprintln!(
                "{}: {} added, {} skipped on repeat",
                bank.name(),
                first.added,
                again.skipped
            );
            assert_eq!((again.added, again.skipped), (0, s.txns.len()));
        }
        assert_eq!(st.accounts().unwrap().len(), 3);
    }
}
