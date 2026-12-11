//! Expenses as CSV, one row per spending row, oldest first.

use super::{Report, fmt};

/// Quote a field when it needs it. A text field that a spreadsheet could read as a formula
/// gets a leading apostrophe, so a hostile narration cannot run anything.
fn field(s: &str, text: bool) -> String {
    let guarded = if text && s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

pub fn expenses(r: &Report) -> String {
    let mut out =
        String::from("date,account,narration,merchant,category,tags,amount_inr,balance_inr\r\n");
    let mut lines: Vec<&super::Line> = r.all.expenses.iter().collect();
    lines.sort_by_key(|l| l.date);
    for l in lines {
        let cells = [
            field(&l.date.to_string(), false),
            field(&l.account, true),
            field(&l.narration, true),
            field(l.merchant.as_deref().unwrap_or(""), true),
            field(l.category.as_deref().unwrap_or(""), true),
            field(&l.tags.join("; "), true),
            fmt::plain(l.amount),
            fmt::plain(l.balance),
        ];
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_guards() {
        assert_eq!(field("a,b", true), "\"a,b\"");
        assert_eq!(field("say \"hi\"", true), "\"say \"\"hi\"\"\"");
        assert_eq!(field("=1+1", true), "'=1+1");
        assert_eq!(field("-5", false), "-5");
    }

    #[test]
    fn one_row_per_expense() {
        let r = super::super::testdata::report();
        let text = expenses(&r);
        assert_eq!(text.lines().count(), 1 + 4);
        assert!(text.contains("'=HYPERLINK"));
        assert!(text.contains(",team lunch,"));
        assert!(text.contains(",office,"));
        assert!(!text.contains("Own transfer"));
        // Oldest first.
        assert!(text.lines().nth(1).unwrap().starts_with("2026-04-02"));
    }
}
