//! IDFC First Bank statement parser. Input is text from `pdf::to_text`.
//!
//! The date line comes first. Wrapped narration lines follow it and can break a word,
//! so they are joined without a space.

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
    let customer_id = find(r"CUSTOMER ID\s*:\s*(\d+)").ok_or("customer ID not found")?;
    let account_no = find(r"ACCOUNT NO\s*:\s*(\d+)").ok_or("account number not found")?;

    // Under the "Opening Balance  Total Debit ..." header: opening, debit, credit, closing.
    let summary = Regex::new(
        r"(?m)^Opening Balance\s+Total Debit.*\n\s*([\d,.]+)\s+[\d,.]+\s+[\d,.]+\s+([\d,.]+)\s*$",
    )
    .unwrap();
    let c = summary.captures(text).ok_or("summary not found")?;
    let opening = paise(&c[1]).ok_or("bad opening")?;
    let closing = paise(&c[2]).ok_or("bad closing")?;

    let row = Regex::new(r"^(\d{2}-[A-Za-z]{3}-\d{4})\s+\d{2}-[A-Za-z]{3}-\d{4}\s+(.*?)\s+([\d,]+\.\d{2})\s+([\d,]+\.\d{2})$").unwrap();
    let page = Regex::new(r"^Page \d+ of \d+$").unwrap();
    let mut txns: Vec<Txn> = Vec::new();
    let mut in_header = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('\u{2022}') {
            break; // the notes after the last page
        } else if line.starts_with("STATEMENT OF ACCOUNT") {
            in_header = true; // repeats on each page, up to the "Date No" column line
        } else if in_header {
            in_header = line.split_whitespace().collect::<Vec<_>>() != ["Date", "No"];
        } else if line.is_empty() || page.is_match(line) || line.contains("KRM Tower") {
        } else if let Some(c) = row.captures(line) {
            let date = NaiveDate::parse_from_str(&c[1], "%d-%b-%Y").map_err(|e| e.to_string())?;
            let narration = c[2].to_string();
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
        } else if let Some(t) = txns.last_mut() {
            t.narration.push_str(line);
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

    // Made-up data in the IDFC First layout, with a page break.
    const SAMPLE: &str = "\
STATEMENT OF ACCOUNT
CUSTOMER ID   :   1234567890
ACCOUNT NO   :   10000000001
Opening Balance   Total Debit   Total Credit   Closing Balance
1,00,000.00   1,250.50   2,000.00   1,00,749.50
Transaction Date   Value Date   Particulars   Debit   Credit   Balance
Date   No
Opening Balance   1,00,000.00
01-Jan-2026   01-Jan-2026   UPI/DR/111122223333/TEST/S   1,250.50   98,749.50
BIN/shop/Paid vi
a TEST
Bank Address, KRM Tower. 7th Floor
Page 1 of 2
STATEMENT OF ACCOUNT
CUSTOMER ID   :   1234567890
Opening Balance   Total Debit   Total Credit   Closing Balance
1,00,000.00   1,250.50   2,000.00   1,00,749.50
Date   No
05-Jan-2026   05-Jan-2026   SALARY   2,000.00   1,00,749.50
\u{2022} Notes follow.
";

    #[test]
    fn parses_made_up_statement() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.customer_id, "1234567890");
        assert_eq!(
            s.txns.iter().map(|t| t.amount).collect::<Vec<_>>(),
            [-125050, 200000]
        );
        assert_eq!(
            s.txns[0].narration,
            "UPI/DR/111122223333/TEST/SBIN/shop/Paid via TEST"
        );
    }

    #[test]
    fn rejects_wrong_closing_balance() {
        assert!(parse(&SAMPLE.replacen("1,00,749.50\n", "1,00,000.50\n", 1)).is_err());
    }

    /// Run: BAHI_IDFC_PDF=<pdf> cargo test -- --ignored
    #[test]
    #[ignore]
    fn real_statement() {
        let text = crate::pdf::to_text(&std::env::var("BAHI_IDFC_PDF").unwrap(), None).unwrap();
        eprintln!("{} rows", parse(&text).unwrap().txns.len());
    }
}
