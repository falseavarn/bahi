//! Bahi core: statement model and bank parsers.

pub mod axis;
pub mod backup;
pub mod bank;
pub mod export;
pub mod filter;
pub mod hdfc;
pub mod idfc;
pub mod patterns;
pub mod pdf;
pub mod recurring;
pub mod reports;
pub mod rules;
pub mod sorting;
pub mod store;
pub mod tags;
pub mod transfers;

use chrono::NaiveDate;

/// One statement row. Amounts are integer paise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Txn {
    pub date: NaiveDate,
    pub narration: String,
    pub reference: String,
    /// Credit is positive. Debit is negative.
    pub amount: i64,
    pub balance: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// The bank's customer ID. It is the primary key of the account.
    pub customer_id: String,
    pub account_no: String,
    pub opening: i64,
    pub closing: i64,
    pub txns: Vec<Txn>,
}

/// Parse "1,23,456.78" or "123,456.78" to paise.
pub(crate) fn paise(s: &str) -> Option<i64> {
    let (whole, frac) = s
        .replace(',', "")
        .split_once('.')
        .map(|(w, f)| (w.to_string(), f.to_string()))?;
    if frac.len() != 2 {
        return None;
    }
    Some(whole.parse::<i64>().ok()? * 100 + frac.parse::<i64>().ok()?)
}

/// First run of 10 or more digits in a narration. Banks print the UPI or bank reference there.
pub(crate) fn first_ref(narration: &str) -> String {
    let mut run = String::new();
    for ch in narration.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() {
            run.push(ch);
        } else if run.len() >= 10 {
            return run;
        } else {
            run.clear();
        }
    }
    String::new()
}

/// Add a row. The balance change gives the direction, and it must match the printed amount.
pub(crate) fn push_row(
    txns: &mut Vec<Txn>,
    opening: i64,
    date: NaiveDate,
    narration: String,
    reference: String,
    printed: i64,
    balance: i64,
) -> Result<(), String> {
    let amount = balance - txns.last().map_or(opening, |t| t.balance);
    if amount.abs() != printed {
        return Err(format!(
            "row {} ({date}): amount does not match balance change",
            txns.len() + 1
        ));
    }
    txns.push(Txn {
        date,
        narration,
        reference,
        amount,
        balance,
    });
    Ok(())
}

/// Opening balance plus all rows must equal the closing balance.
pub(crate) fn check_total(opening: i64, closing: i64, txns: &[Txn]) -> Result<(), String> {
    if opening + txns.iter().map(|t| t.amount).sum::<i64>() != closing {
        return Err("opening balance plus rows does not equal closing balance".into());
    }
    Ok(())
}
