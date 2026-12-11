//! Axis Bank statement parser. Input is text from `pdf::to_text`.
//!
//! A narration starts on the line above the row's date line and ends on the date line.

use crate::{Statement, Txn, check_total, first_ref, paise, push_row};
use chrono::NaiveDate;
use regex::Regex;

pub fn parse(text: &str) -> Result<Statement, String> {
    let find = |re: &str| {
        Regex::new(re)
            .unwrap()
            .captures(text)
            .map(|c| c[1].to_string())
    };
    let customer_id = find(r"Customer ID:\s*(\d+)").ok_or("customer ID not found")?;
    let account_no = find(r"Account No:\s*(\d+)").ok_or("account number not found")?;
    let opening =
        paise(&find(r"OPENING BALANCE\s+([\d,]+\.\d{2})").ok_or("opening balance not found")?)
            .ok_or("bad opening")?;
    let closing =
        paise(&find(r"CLOSING BALANCE\s+([\d,]+\.\d{2})").ok_or("closing balance not found")?)
            .ok_or("bad closing")?;

    // Date, optional narration tail, amount, balance, branch code.
    let row = Regex::new(
        r"^(\d{2}-\d{2}-\d{4})\s+(?:(.*?)\s+)?([\d,]+\.\d{2})\s+([\d,]+\.\d{2})\s+\d{3,4}\s*$",
    )
    .unwrap();
    let mut txns: Vec<Txn> = Vec::new();
    let mut pending: Vec<&str> = Vec::new();
    let mut in_table = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("OPENING BALANCE") {
            in_table = true;
        } else if line.starts_with("TRANSACTION TOTAL") {
            break;
        } else if !in_table || line.is_empty() {
        } else if let Some(c) = row.captures(line) {
            let date = NaiveDate::parse_from_str(&c[1], "%d-%m-%Y").map_err(|e| e.to_string())?;
            pending.extend(c.get(2).map(|m| m.as_str()));
            let narration = pending.join(" ");
            pending.clear();
            let reference = first_ref(&narration);
            push_row(
                &mut txns,
                opening,
                date,
                narration,
                reference,
                paise(&c[3]).ok_or("bad amount")?,
                paise(&c[4]).ok_or("bad balance")?,
            )?;
        } else {
            pending.push(line);
        }
    }
    check_total(opening, closing, &txns)?;
    Ok(Statement {
        customer_id,
        account_no,
        opening,
        closing,
        txns,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made-up data in the Axis layout.
    const SAMPLE: &str = "\
Customer ID: 11112222   IFSC Code: UTIB0000000
Statement of Axis Account No: 99900011122233 for the period (From: 01-01-2026  To: 31-01-2026)
Tran Date   Chq No   Particulars   Debit   Credit   Balance   Init.
Br
OPENING BALANCE   1000.00
UPI/P2A/111122223333/TEST
01-01-2026   SHOP /Paid via/   250.50   749.50   3029
SB:99900011122233:Int.Pd:01-10-2025 to 31-
02-01-2026   12-2025   181.00   930.50   3029
TRANSACTION TOTAL   250.50   181.00
CLOSING BALANCE   930.50
";

    #[test]
    fn parses_made_up_statement() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(
            (s.customer_id.as_str(), s.account_no.as_str()),
            ("11112222", "99900011122233")
        );
        assert_eq!(
            s.txns.iter().map(|t| t.amount).collect::<Vec<_>>(),
            [-25050, 18100]
        );
        assert_eq!(
            s.txns[0].narration,
            "UPI/P2A/111122223333/TEST SHOP /Paid via/"
        );
        assert_eq!(s.txns[0].reference, "111122223333");
    }

    #[test]
    fn rejects_wrong_closing_balance() {
        assert!(
            parse(&SAMPLE.replace("CLOSING BALANCE   930.50", "CLOSING BALANCE   931.50")).is_err()
        );
    }

    /// Run: BAHI_AXIS_PDF=<pdf> cargo test -- --ignored
    #[test]
    #[ignore]
    fn real_statement() {
        let text = crate::pdf::to_text(&std::env::var("BAHI_AXIS_PDF").unwrap(), None).unwrap();
        eprintln!("{} rows", parse(&text).unwrap().txns.len());
    }
}
