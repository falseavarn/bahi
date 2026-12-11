//! Find the bank from statement text, then call its parser.

use crate::{Statement, axis, hdfc, idfc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bank {
    Hdfc,
    Axis,
    Idfc,
}

impl Bank {
    pub fn code(self) -> &'static str {
        match self {
            Bank::Hdfc => "hdfc",
            Bank::Axis => "axis",
            Bank::Idfc => "idfc",
        }
    }

    pub fn from_code(code: &str) -> Option<Bank> {
        [Bank::Hdfc, Bank::Axis, Bank::Idfc]
            .into_iter()
            .find(|b| b.code() == code)
    }

    pub fn name(self) -> &'static str {
        match self {
            Bank::Hdfc => "HDFC Bank",
            Bank::Axis => "Axis Bank",
            Bank::Idfc => "IDFC First Bank",
        }
    }
}

/// Each bank has header text that the others lack. Narrations are not used, because an Axis
/// narration can say "HDFC". The answer is `None` unless exactly one bank matches.
pub fn detect(text: &str) -> Option<Bank> {
    let hits: Vec<Bank> = [
        (Bank::Axis, text.contains("Statement of Axis Account No")),
        (
            Bank::Idfc,
            text.contains("STATEMENT OF ACCOUNT") && text.contains("CUSTOMER ID"),
        ),
        (
            Bank::Hdfc,
            text.contains("Chq./Ref.No.") && text.contains("Cust ID"),
        ),
    ]
    .into_iter()
    .filter_map(|(b, hit)| hit.then_some(b))
    .collect();
    if let [bank] = hits[..] {
        Some(bank)
    } else {
        None
    }
}

pub fn parse_any(text: &str) -> Result<(Bank, Statement), String> {
    let bank = detect(text).ok_or("bank not recognized")?;
    let statement = match bank {
        Bank::Hdfc => hdfc::parse(text),
        Bank::Axis => axis::parse(text),
        Bank::Idfc => idfc::parse(text),
    }?;
    Ok((bank, statement))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_each_bank() {
        assert_eq!(
            detect("Statement of Axis Account No: 1 for the period"),
            Some(Bank::Axis)
        );
        assert_eq!(
            detect("STATEMENT OF ACCOUNT\nCUSTOMER ID : 1"),
            Some(Bank::Idfc)
        );
        assert_eq!(
            detect("Date Narration Chq./Ref.No. Value Dt\nCust ID : 1"),
            Some(Bank::Hdfc)
        );
    }

    #[test]
    fn narration_does_not_confuse_detection() {
        let axis = "Statement of Axis Account No: 1\nUPI/Paid via/HDFC BANK LTD Cust ID";
        assert_eq!(detect(axis), Some(Bank::Axis));
    }

    #[test]
    fn unknown_or_ambiguous_is_none() {
        assert_eq!(detect("hello"), None);
        assert_eq!(
            detect("Statement of Axis Account No\nSTATEMENT OF ACCOUNT CUSTOMER ID"),
            None
        );
    }

    #[test]
    fn codes_round_trip() {
        for b in [Bank::Hdfc, Bank::Axis, Bank::Idfc] {
            assert_eq!(Bank::from_code(b.code()), Some(b));
        }
    }
}
