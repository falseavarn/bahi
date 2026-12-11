//! SQLite store. Amounts are integer paise. Dates are ISO text.

use crate::{
    Statement, Txn,
    bank::Bank,
    patterns::{self, Pattern},
    tags::{self, TagRule},
};
use chrono::NaiveDate;
use rusqlite::{Connection, params};
use std::collections::HashMap;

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
CREATE TABLE IF NOT EXISTS patterns (
    id       INTEGER PRIMARY KEY,
    merchant TEXT NOT NULL,
    category TEXT NOT NULL,
    regex    TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS tag_rules (
    id    INTEGER PRIMARY KEY,
    tag   TEXT NOT NULL,
    regex TEXT NOT NULL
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
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store(conn))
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

    /// The user's own patterns, oldest first. Built-in patterns are not stored.
    pub fn patterns(&self) -> Result<Vec<Pattern>> {
        let mut q = self
            .0
            .prepare("SELECT id, merchant, category, regex FROM patterns ORDER BY id")?;
        q.query_map([], |r| {
            Ok(Pattern {
                id: r.get(0)?,
                merchant: r.get(1)?,
                category: r.get(2)?,
                regex: r.get(3)?,
            })
        })?
        .collect()
    }

    /// The regex is checked first.
    pub fn add_pattern(
        &self,
        merchant: &str,
        category: &str,
        regex: &str,
    ) -> std::result::Result<i64, PatternError> {
        patterns::validate(regex).map_err(PatternError::BadRegex)?;
        self.0
            .execute(
                "INSERT INTO patterns (merchant, category, regex) VALUES (?1, ?2, ?3)",
                params![merchant, category, regex],
            )
            .map_err(PatternError::Db)?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn delete_pattern(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM patterns WHERE id = ?1", [id])?;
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
            .ok_or_else(|| format!("A tag is 1 to {} characters with no comma.", tags::MAX_LEN))?;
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

    pub fn tag_rules(&self) -> Result<Vec<TagRule>> {
        let mut q = self
            .0
            .prepare("SELECT id, tag, regex FROM tag_rules ORDER BY id")?;
        q.query_map([], |r| {
            Ok(TagRule {
                id: r.get(0)?,
                tag: r.get(1)?,
                regex: r.get(2)?,
            })
        })?
        .collect()
    }

    /// Rows whose narration matches the regex get the tag, from now on and for old rows too.
    pub fn add_tag_rule(&self, tag: &str, regex: &str) -> std::result::Result<i64, String> {
        let tag = tags::normalize(tag)
            .ok_or_else(|| format!("A tag is 1 to {} characters with no comma.", tags::MAX_LEN))?;
        patterns::validate(regex)?;
        self.0
            .execute(
                "INSERT INTO tag_rules (tag, regex) VALUES (?1, ?2)",
                params![tag, regex],
            )
            .map_err(|e| e.to_string())?;
        let id = self.0.last_insert_rowid();
        self.ensure_color(&tag).map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn delete_tag_rule(&self, id: i64) -> Result<()> {
        self.0
            .execute("DELETE FROM tag_rules WHERE id = ?1", [id])?;
        Ok(())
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
        let id = st.add_pattern("My landlord", "Rent", "JANESMITH").unwrap();
        let mine = st.patterns().unwrap();
        assert_eq!(mine.len(), 1);
        let c = patterns::Categorizer::new(&mine).unwrap();
        assert_eq!(c.categorize("UPI-JANE SMITH").unwrap().category, "Rent");
        st.delete_pattern(id).unwrap();
        assert!(st.patterns().unwrap().is_empty());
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
