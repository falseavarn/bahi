//! Everything the screens read. It is loaded from the store, and reloaded after a change.

use bahi_core::{
    Txn,
    patterns::{Categorizer, Pattern},
    reports::Row,
    store::{Account, Store},
    transfers::{Leg, match_own},
};
use chrono::NaiveDate;

pub struct Tx {
    pub account_id: i64,
    pub txn: Txn,
    pub merchant: Option<String>,
    pub category: Option<String>,
}

pub struct AccountInfo {
    pub account: Account,
    pub rows: usize,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub balance: Option<i64>,
}

pub struct Data {
    pub accounts: Vec<AccountInfo>,
    /// Every row of every account, newest first.
    pub txs: Vec<Tx>,
    pub user_patterns: Vec<Pattern>,
    pub categorizer: Categorizer,
    pub as_of: Option<NaiveDate>,
    /// Rows that are one half of a move between two of the user's accounts.
    pub own_moves: usize,
}

impl Data {
    pub fn load(store: &Store) -> Result<Data, String> {
        let user_patterns = store.patterns().map_err(|e| e.to_string())?;
        let categorizer = Categorizer::new(&user_patterns)?;
        let (mut accounts, mut txs) = (Vec::new(), Vec::new());
        for account in store.accounts().map_err(|e| e.to_string())? {
            let rows = store.txns(account.id).map_err(|e| e.to_string())?;
            accounts.push(AccountInfo {
                rows: rows.len(),
                from: rows.first().map(|t| t.date),
                to: rows.last().map(|t| t.date),
                balance: rows.last().map(|t| t.balance),
                account: account.clone(),
            });
            for txn in rows {
                let p = categorizer.categorize(&txn.narration);
                txs.push(Tx {
                    account_id: account.id,
                    merchant: p.map(|p| p.merchant.clone()),
                    category: p.map(|p| p.category.clone()),
                    txn,
                });
            }
        }
        // Rows no rule claimed (or called Transfers) can be halves of a move between own accounts.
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
        let as_of = txs.first().map(|t| t.txn.date);
        Ok(Data {
            accounts,
            txs,
            user_patterns,
            categorizer,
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
