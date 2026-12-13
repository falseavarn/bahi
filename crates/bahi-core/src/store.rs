//! SQLite store. Amounts are integer paise. Dates are ISO text.

use crate::recurring;
use crate::rules::{self, Step};
use crate::{Statement, Txn, bank::Bank};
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
    /// Drop the hand edits of the row, so the rules decide its category and tags again.
    Reset(i64),
}

pub struct Store(pub(crate) Connection, Option<Watcher>);

/// What a change is doing right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// A new step, in words for the user.
    Task(String),
    /// How many items of the current step are done, and how many there are.
    Count(usize, usize),
}

type Watcher = Box<dyn Fn(Progress) + Send>;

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
    -- NULL is Uncategorized. A row the user changed by hand has `edited` set: rules leave it
    -- alone until the user asks to apply them to all rows.
    category   TEXT,
    edited     INTEGER NOT NULL DEFAULT 0,
    UNIQUE (account_id, date, amount, balance, nth)
);
-- A category exists on its own, so it can be empty.
CREATE TABLE IF NOT EXISTS categories (
    name TEXT PRIMARY KEY
);
-- A pattern is a label with one or more regexes. It names the merchant of a narration.
CREATE TABLE IF NOT EXISTS pattern_groups (
    id      INTEGER PRIMARY KEY,
    label   TEXT NOT NULL UNIQUE COLLATE NOCASE,
    builtin INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS patterns (
    id       INTEGER PRIMARY KEY,
    group_id INTEGER NOT NULL REFERENCES pattern_groups(id) ON DELETE CASCADE,
    regex    TEXT NOT NULL
);
-- A rule takes the rows of its patterns through a flow of boxes. Rules run in the order
-- builtin, pos, id. The first category a row gets stays. Every tag is added.
CREATE TABLE IF NOT EXISTS rules (
    id       INTEGER PRIMARY KEY,
    pos      INTEGER NOT NULL,
    -- A JSON array of pattern ids, like [3,7]. A row needs one of them.
    patterns TEXT NOT NULL,
    -- The flow of boxes, as TOML (`rules::Step`).
    steps    TEXT NOT NULL,
    builtin  INTEGER NOT NULL DEFAULT 0,
    -- Disabled by the user.
    off      INTEGER NOT NULL DEFAULT 0,
    -- A system flow that the user edited.
    changed  INTEGER NOT NULL DEFAULT 0,
    -- The merchant of the seed line that a system flow came from.
    seed     TEXT,
    -- What the user calls the flow.
    name     TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS tag_colors (
    tag   TEXT PRIMARY KEY,
    color TEXT NOT NULL -- #RRGGBB
);
-- Every tag a row has now, from rules and by hand.
CREATE TABLE IF NOT EXISTS txn_tags (
    txn_id INTEGER NOT NULL REFERENCES txns(id) ON DELETE CASCADE,
    tag    TEXT NOT NULL,
    PRIMARY KEY (txn_id, tag)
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

/// Version 2: patterns are groups, rules give category and tags, a row keeps its own category.
pub(crate) const SCHEMA_VERSION: i64 = 2;

type Result<T> = rusqlite::Result<T>;

impl Store {
    pub fn open(path: &str) -> Result<Store> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Watch what the changes do, step by step.
    pub fn on_progress(&mut self, f: impl Fn(Progress) + Send + 'static) {
        self.1 = Some(Box::new(f));
    }

    fn tell(&self, p: Progress) {
        if let Some(f) = &self.1 {
            f(p);
        }
    }

    /// A new step starts.
    pub fn say(&self, task: impl Into<String>) {
        self.tell(Progress::Task(task.into()));
    }

    pub(crate) fn step(&self, done: usize, of: usize) {
        self.tell(Progress::Count(done, of));
    }

    /// Make the tables of a new database. A database from an older Bahi is refused and left
    /// as it is.
    pub(crate) fn init(conn: Connection) -> Result<Store> {
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let old: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'accounts'",
            [],
            |r| r.get(0),
        )?;
        let store = Store(conn, None);
        if version >= SCHEMA_VERSION {
            // Tables added later within one version.
            store.0.execute_batch(SCHEMA)?;
            store.rules_to_flows()?;
            store.add_flow_columns()?;
            return Ok(store);
        }
        if old > 0 {
            return Err(rusqlite::Error::ToSqlConversionFailure(
                "this database is from an older Bahi. Move the file away, then import your statements again.".into(),
            ));
        }
        // One transaction, so a stop half way does not leave a file that looks old.
        let tx = store.0.unchecked_transaction()?;
        store.0.execute_batch(SCHEMA)?;
        store.insert_builtins()?;
        store
            .0
            .execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        tx.commit()?;
        Ok(store)
    }

    /// An earlier rule had one condition, one category and its tags in `rule_tags`, and at first
    /// one pattern in `group_id`. Now it has a list of patterns and a flow of boxes. SQLite
    /// cannot change those columns in place, so the table is copied.
    fn rules_to_flows(&self) -> Result<()> {
        let has = |column: &str| -> Result<bool> {
            self.0.query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info('rules') WHERE name = ?1",
                [column],
                |r| r.get(0),
            )
        };
        if !has("filter")? {
            return Ok(());
        }
        let patterns = if has("group_id")? {
            "json_array(group_id)"
        } else {
            "patterns"
        };
        let tx = self.0.unchecked_transaction()?;
        let mut old = Vec::new();
        {
            let mut q = tx.prepare(&format!(
                "SELECT id, pos, {patterns}, filter, category, builtin FROM rules"
            ))?;
            let mut tags =
                tx.prepare("SELECT tag FROM rule_tags WHERE rule_id = ?1 ORDER BY tag")?;
            let mut rows = q.query([])?;
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                let tags = tags
                    .query_map([id], |t| t.get(0))?
                    .collect::<Result<Vec<String>>>()?;
                let steps = Step::simple(&r.get::<_, String>(3)?, &r.get::<_, String>(4)?, &tags);
                old.push((
                    id,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    rules::to_text(&steps),
                    r.get::<_, i64>(5)?,
                ));
            }
        }
        // `rule_tags` goes first, so dropping `rules` has nothing to cascade into.
        tx.execute_batch("DROP TABLE rule_tags; DROP TABLE rules;")?;
        tx.execute_batch(SCHEMA)?;
        for r in old {
            tx.execute(
                "INSERT INTO rules (id, pos, patterns, steps, builtin) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![r.0, r.1, r.2, r.3, r.4],
            )?;
        }
        tx.commit()
    }

    /// Columns that came after the flows. A system flow from an earlier database learns which
    /// seed line it came from, so it can be restored.
    fn add_flow_columns(&self) -> Result<()> {
        for column in [
            "off INTEGER NOT NULL DEFAULT 0",
            "changed INTEGER NOT NULL DEFAULT 0",
            "seed TEXT",
            "name TEXT NOT NULL DEFAULT ''",
        ] {
            let name = column.split(' ').next().unwrap_or_default();
            let has: bool = self.0.query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info('rules') WHERE name = ?1",
                [name],
                |r| r.get(0),
            )?;
            if !has {
                self.0
                    .execute_batch(&format!("ALTER TABLE rules ADD COLUMN {column}"))?;
            }
        }
        for s in crate::patterns::seed() {
            self.0.execute(
                "UPDATE rules SET seed = ?1 WHERE builtin = 1 AND seed IS NULL AND EXISTS (
                     SELECT 1 FROM pattern_groups g
                     WHERE g.label = ?1 AND g.id = json_extract(rules.patterns, '$[0]'))",
                [&s.merchant],
            )?;
        }
        Ok(())
    }

    /// Add a statement. The account is made on first use. Rows already stored are skipped.
    /// `source` is the file name, for the import log.
    pub fn import(&mut self, bank: Bank, s: &Statement, source: &str) -> Result<Import> {
        self.say(format!("Adding {} rows from {source}", s.txns.len()));
        // The transaction borrows the connection, so the watcher moves out for the loop.
        let watcher = self.1.take();
        let result = self.insert_rows(bank, s, source, &watcher);
        self.1 = watcher;
        let (account_id, added, skipped) = result?;
        self.say(format!(
            "Added {added} new rows, {skipped} were already stored"
        ));
        if added > 0 {
            self.apply_rules(false)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
        }
        Ok(Import {
            account_id,
            added,
            skipped,
        })
    }

    fn insert_rows(
        &mut self,
        bank: Bank,
        s: &Statement,
        source: &str,
        watcher: &Option<Watcher>,
    ) -> Result<(i64, usize, usize)> {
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
            for (i, t) in s.txns.iter().enumerate() {
                if let Some(f) = watcher {
                    f(Progress::Count(i + 1, s.txns.len()));
                }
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
        Ok((account_id, added, skipped))
    }

    pub fn rec_groups(&self) -> Result<Vec<String>> {
        let mut q = self
            .0
            .prepare("SELECT name FROM recurring_groups ORDER BY pos, name")?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    /// Make a group at the end of the tabs. It must be new.
    pub fn add_rec_group(&self, name: &str) -> std::result::Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A group needs a name.".into());
        }
        if self
            .rec_groups()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|g| g.eq_ignore_ascii_case(name))
        {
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
        if self
            .rec_groups()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|g| g.eq_ignore_ascii_case(new))
        {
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
        let mut q = self
            .0
            .prepare("SELECT merchant, grp FROM recurring_assign")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Put a merchant in a group by hand, or `None` to let the rules decide again.
    pub fn set_rec_assign(
        &self,
        merchant: &str,
        group: Option<&str>,
    ) -> std::result::Result<(), String> {
        let e = |e: rusqlite::Error| e.to_string();
        match group.map(str::trim).filter(|g| !g.is_empty()) {
            Some(g) => {
                let g = match self
                    .rec_groups()
                    .map_err(e)?
                    .into_iter()
                    .find(|x| x.eq_ignore_ascii_case(g))
                {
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
                self.0
                    .execute(
                        "DELETE FROM recurring_assign WHERE merchant = ?1",
                        [merchant],
                    )
                    .map_err(e)?;
            }
        }
        Ok(())
    }

    /// Auto-sort rules in the order they are tried.
    pub fn rec_rules(&self) -> Result<Vec<recurring::Rule>> {
        let mut q = self
            .0
            .prepare("SELECT id, grp, field, value FROM recurring_rules ORDER BY pos, id")?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, group, field, value) = r?;
            if let Some(field) = recurring::RuleField::from_code(&field) {
                out.push(recurring::Rule {
                    id,
                    group,
                    field,
                    value,
                });
            }
        }
        Ok(out)
    }

    /// Add a rule at the end. The value is checked, and the group is made if it is new.
    pub fn add_rec_rule(
        &self,
        group: &str,
        field: recurring::RuleField,
        value: &str,
    ) -> std::result::Result<i64, String> {
        let value = recurring::check_rule_value(field, value)?;
        let e = |e: rusqlite::Error| e.to_string();
        let group = match self
            .rec_groups()
            .map_err(e)?
            .into_iter()
            .find(|x| x.eq_ignore_ascii_case(group.trim()))
        {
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
    pub fn update_rec_rule(
        &self,
        id: i64,
        group: &str,
        field: recurring::RuleField,
        value: &str,
    ) -> std::result::Result<(), String> {
        let value = recurring::check_rule_value(field, value)?;
        let e = |e: rusqlite::Error| e.to_string();
        let group = match self
            .rec_groups()
            .map_err(e)?
            .into_iter()
            .find(|x| x.eq_ignore_ascii_case(group.trim()))
        {
            Some(existing) => existing,
            None => self.add_rec_group(group)?,
        };
        self.0
            .execute(
                "UPDATE recurring_rules SET grp = ?2, field = ?3, value = ?4 WHERE id = ?1",
                params![id, group, field.code(), value],
            )
            .map_err(e)?;
        Ok(())
    }

    pub fn delete_rec_rule(&self, id: i64) -> Result<()> {
        self.0
            .execute("DELETE FROM recurring_rules WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Move a rule one place earlier (`up`) or later in the order the rules are tried.
    pub fn move_rec_rule(&self, id: i64, up: bool) -> Result<()> {
        let rules = self.rec_rules()?;
        let Some(i) = rules.iter().position(|r| r.id == id) else {
            return Ok(());
        };
        let j = if up {
            i.checked_sub(1)
        } else {
            Some(i + 1).filter(|&j| j < rules.len())
        };
        let Some(j) = j else {
            return Ok(());
        };
        // Write the whole order, so equal positions cannot swap back.
        let mut order: Vec<i64> = rules.iter().map(|r| r.id).collect();
        order.swap(i, j);
        for (pos, id) in order.into_iter().enumerate() {
            self.0.execute(
                "UPDATE recurring_rules SET pos = ?2 WHERE id = ?1",
                params![id, pos as i64],
            )?;
        }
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
                rows.push(Txn {
                    date: last,
                    narration: format!("m{m}x{amount}"),
                    reference: String::new(),
                    amount,
                    balance,
                });
            }
        }
        rows
    }

    #[test]
    fn yearly_and_monthly_statements_in_any_order_give_the_same_rows() {
        use chrono::Datelike;
        let rows = year_rows();
        let month = |m: u32| -> Vec<Txn> {
            rows.iter()
                .filter(|t| t.date.month() == m)
                .cloned()
                .collect()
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
                id = st
                    .import(Bank::Hdfc, &statement(txns), "x")
                    .unwrap()
                    .account_id;
            }
            let got: Vec<_> = st
                .txns(id)
                .unwrap()
                .iter()
                .map(|t| (t.date, t.amount, t.balance))
                .collect();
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
    fn recurring_groups_hand_picks_and_rules() {
        use crate::recurring::RuleField;
        let st = Store::in_memory().unwrap();
        st.add_rec_group("Bills").unwrap();
        assert!(
            st.add_rec_group("bills").is_err(),
            "names are unique, ignoring case"
        );
        st.set_rec_assign("Netflix", Some("Fun")).unwrap(); // makes the group
        assert_eq!(st.rec_groups().unwrap(), vec!["Bills", "Fun"]);
        let a = st
            .add_rec_rule("Bills", RuleField::Merchant, " power ")
            .unwrap();
        let b = st
            .add_rec_rule("Fun", RuleField::Cadence, "weekly")
            .unwrap();
        assert!(
            st.add_rec_rule("Fun", RuleField::AmountOver, "abc")
                .is_err()
        );
        st.move_rec_rule(b, true).unwrap();
        assert_eq!(
            st.rec_rules()
                .unwrap()
                .iter()
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            vec![b, a]
        );
        assert_eq!(st.rec_rules().unwrap()[1].value, "power");
        st.update_rec_rule(a, "Bills", RuleField::Merchant, "electric")
            .unwrap();
        assert_eq!(st.rec_rules().unwrap()[1].value, "electric");
        assert!(
            st.update_rec_rule(a, "Bills", RuleField::Cadence, "yearly")
                .is_err()
        );
        st.rename_rec_group("Fun", "Streaming").unwrap();
        assert_eq!(st.rec_assign().unwrap()["Netflix"], "Streaming");
        assert_eq!(st.rec_rules().unwrap()[0].group, "Streaming");
        st.delete_rec_group("Streaming").unwrap();
        assert!(st.rec_assign().unwrap().is_empty());
        assert_eq!(st.rec_rules().unwrap().len(), 1);
        st.set_rec_assign("X", None).unwrap();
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

    #[test]
    fn earlier_rules_tables_become_flows_and_keep_their_tags() {
        for (column, value) in [
            (
                "group_id INTEGER NOT NULL REFERENCES pattern_groups(id) ON DELETE CASCADE",
                "4",
            ),
            ("patterns TEXT NOT NULL", "'[4]'"),
        ] {
            let conn = Connection::open_in_memory().unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            let name = column.split(' ').next().unwrap();
            conn.execute_batch(&format!(
                "DROP TABLE rules;
                 CREATE TABLE rules (
                     id INTEGER PRIMARY KEY, pos INTEGER NOT NULL, {column},
                     filter TEXT NOT NULL DEFAULT '', category TEXT NOT NULL DEFAULT '',
                     builtin INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE TABLE rule_tags (
                     rule_id INTEGER NOT NULL REFERENCES rules(id) ON DELETE CASCADE,
                     tag TEXT NOT NULL, PRIMARY KEY (rule_id, tag)
                 );
                 INSERT INTO pattern_groups (id, label) VALUES (4, 'Cafe');
                 INSERT INTO rules (id, pos, {name}, filter, category) VALUES (9, 0, {value}, '-amt:>5', 'Food');
                 INSERT INTO rule_tags (rule_id, tag) VALUES (9, 'treat');
                 PRAGMA user_version = {SCHEMA_VERSION};"
            ))
            .unwrap();
            let store = Store::init(conn).unwrap();
            let rules = store.rules().unwrap();
            assert_eq!((rules[0].id, &rules[0].patterns), (9, &vec![4]));
            assert_eq!(
                rules[0].steps,
                Step::simple("-amt:>5", "Food", &["treat".into()])
            );
            assert!(!rules[0].off && !rules[0].changed);
            store.delete_rule(9).unwrap();
        }
    }

    #[test]
    fn flows_saved_before_disable_get_the_new_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        conn.execute_batch(&format!(
            "DROP TABLE rules;
             CREATE TABLE rules (id INTEGER PRIMARY KEY, pos INTEGER NOT NULL,
                 patterns TEXT NOT NULL, steps TEXT NOT NULL, builtin INTEGER NOT NULL DEFAULT 0);
             INSERT INTO pattern_groups (id, label) VALUES (4, 'Swiggy');
             INSERT INTO rules VALUES (9, 0, '[4]', '', 1);
             PRAGMA user_version = {SCHEMA_VERSION};"
        ))
        .unwrap();
        let store = Store::init(conn).unwrap();
        let rule = &store.rules().unwrap()[0];
        assert!(rule.builtin && !rule.off && !rule.changed);
        // The system flow knows its seed line, so it can be restored.
        store.restore_rule(9).unwrap();
        assert_eq!(
            store.rules().unwrap()[0].steps,
            Step::simple("", "Food", &[])
        );
    }

    #[test]
    fn an_older_database_is_refused_and_left_alone() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE accounts (id INTEGER PRIMARY KEY); PRAGMA user_version = 1;")
            .unwrap();
        let e = Store::init(c).err().unwrap();
        assert!(e.to_string().contains("older Bahi"), "{e}");
    }
}
