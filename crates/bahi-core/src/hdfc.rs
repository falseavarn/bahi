//! HDFC statement parser. Input is the text of `pdftotext -layout`.

use crate::{Statement, Txn, check_total, paise, push_row};
use chrono::NaiveDate;
use regex::Regex;

pub fn parse(text: &str) -> Result<Statement, String> {
    let txn_re = Regex::new(
        r"^\s*(\d{2}/\d{2}/\d{2})\s+(.+?)\s+([A-Z0-9]{10,30})\s+\d{2}/\d{2}/\d{2}\s+([\d,]+\.\d{2})\s+([\d,]+\.\d{2})\s*$",
    )
    .unwrap();
    let field = |name: &str| -> Option<String> {
        let re = Regex::new(&format!(r"{name}\s*:\s*(\d+)")).unwrap();
        re.captures(text).map(|c| c[1].to_string())
    };
    let customer_id = field("Cust ID").ok_or("customer ID not found")?;
    let account_no = field("Account No").ok_or("account number not found")?;

    // Summary row sits under the "Dr Count" header: opening, dr, cr, debits, credits, closing.
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| {
            l.split_whitespace()
                .collect::<Vec<_>>()
                .windows(2)
                .any(|w| w == ["Dr", "Count"])
        })
        .ok_or("summary not found")?;
    let nums: Vec<&str> = lines
        .get(at + 1)
        .ok_or("summary row missing")?
        .split_whitespace()
        .collect();
    if nums.len() != 6 {
        return Err("summary row has an unexpected shape".into());
    }
    let opening = paise(nums[0]).ok_or("bad opening balance")?;
    let closing = paise(nums[5]).ok_or("bad closing balance")?;

    let mut txns: Vec<Txn> = Vec::new();
    let mut skip_until: Option<&str> = None;
    for line in &lines[..at] {
        if let Some(end) = skip_until {
            if line.contains(end) {
                skip_until = None;
            }
            continue;
        }
        // Page header and footer repeat on every page.
        if line.contains("Page No") {
            skip_until = Some("Statement From");
            continue;
        }
        if line.trim_start().starts_with("*Closing") {
            skip_until = Some("Registered Office Address");
            continue;
        }
        if line.contains("Chq./Ref.No.") || line.trim().is_empty() {
            continue;
        }
        if let Some(c) = txn_re.captures(line) {
            let (d, m, y) = (
                c[1][0..2].parse().unwrap(),
                c[1][3..5].parse().unwrap(),
                c[1][6..8].parse::<i32>().unwrap(),
            );
            let date = NaiveDate::from_ymd_opt(2000 + y, m, d).ok_or("bad date")?;
            let printed = paise(&c[4]).ok_or("bad amount")?;
            let balance = paise(&c[5]).ok_or("bad balance")?;
            push_row(
                &mut txns,
                opening,
                date,
                c[2].trim().to_string(),
                c[3].to_string(),
                printed,
                balance,
            )?;
        } else if let Some(t) = txns.last_mut() {
            t.narration.push(' ');
            t.narration.push_str(line.trim());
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

    // Made-up data in the HDFC layout, with a page break inside a narration.
    const SAMPLE: &str = "\
                                         Page No .: 1                          Statement of account
                                                    Cust ID        : 11112222
                                                    Account No     : 99900011122233 SAVINGS
  Statement From : 01/01/2026                  To : 31/01/2026
    Date        Narration                    Chq./Ref.No.      Value Dt   Withdrawal Amt.   Deposit Amt.   Closing Balance

 01/01/26 UPI-TEST SHOP                       0000111122223333 01/01/26          250.50                      9,749.50

              EXTRA-LINE-ONE
 02/01/26 SALARY                              0000111122224444 02/01/26                          1,00,000.00 109,749.50

*Closing balance includes funds earmarked for hold and uncleared funds
Registered Office Address: Test House
                                         Page No .: 2                          Statement of account
  Statement From : 01/01/2026                  To : 31/01/2026

              CONTINUED-ON-NEXT-PAGE
                 Opening Balance      Dr Count      Cr Count      Debits      Credits      Closing Bal
                   10,000.00              1             1         250.50     100,000.00    109,749.50
";

    #[test]
    fn parses_made_up_statement() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.customer_id, "11112222");
        assert_eq!(s.account_no, "99900011122233");
        assert_eq!(s.txns.len(), 2);
        assert_eq!(s.txns[0].amount, -25050);
        assert_eq!(s.txns[1].amount, 10_000_000);
        assert_eq!(s.txns[0].narration, "UPI-TEST SHOP EXTRA-LINE-ONE");
        assert_eq!(s.txns[1].narration, "SALARY CONTINUED-ON-NEXT-PAGE");
    }

    #[test]
    fn rejects_wrong_closing_balance() {
        let bad = SAMPLE.replace("100,000.00    109,749.50\n", "100,000.00    109,000.00\n");
        assert!(parse(&bad).is_err());
    }
}
