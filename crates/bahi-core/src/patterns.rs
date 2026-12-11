//! Match a narration to a merchant and category.
//!
//! The narration is turned to capitals with all spaces removed before matching, because banks
//! break words across lines ("PAID VIA CR ED"). Write patterns without spaces.

use regex::RegexSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    /// 0 for a built-in pattern.
    pub id: i64,
    pub merchant: String,
    pub category: String,
    pub regex: String,
}

const SEED: &str = include_str!("seed_patterns.tsv");

pub fn seed() -> Vec<Pattern> {
    SEED.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut f = l.split('\t');
            let (merchant, category, regex) =
                (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
            Pattern {
                id: 0,
                merchant: merchant.into(),
                category: category.into(),
                regex: regex.into(),
            }
        })
        .collect()
}

pub fn normalize(narration: &str) -> String {
    narration
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

/// A starting regex for a narration that no rule matches: its first 28 characters (capitals, no
/// spaces), regex marks escaped and each run of digits turned into `\d+`. The user edits it.
pub fn suggest(narration: &str) -> String {
    let mut out = String::new();
    let mut in_digits = false;
    for c in normalize(narration).chars().take(28) {
        if c.is_ascii_digit() {
            if !in_digits {
                out.push_str(r"\d+");
            }
            in_digits = true;
        } else {
            in_digits = false;
            out.push_str(&regex::escape(&c.to_string()));
        }
    }
    out
}

/// Does this regex match the narration, as the categorizer would see it?
pub fn is_match(regex: &str, narration: &str) -> bool {
    regex::Regex::new(&format!("(?i){regex}")).is_ok_and(|re| re.is_match(&normalize(narration)))
}

/// Check one pattern before it is stored.
pub fn validate(regex: &str) -> Result<(), String> {
    regex::Regex::new(&format!("(?i){regex}"))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub struct Categorizer {
    patterns: Vec<Pattern>,
    set: RegexSet,
}

impl Categorizer {
    /// User patterns come first, then the built-in ones. The first match wins.
    pub fn new(user: &[Pattern]) -> Result<Categorizer, String> {
        let patterns: Vec<Pattern> = user.iter().cloned().chain(seed()).collect();
        let set = RegexSet::new(patterns.iter().map(|p| format!("(?i){}", p.regex)))
            .map_err(|e| e.to_string())?;
        Ok(Categorizer { patterns, set })
    }

    pub fn categorize(&self, narration: &str) -> Option<&Pattern> {
        let first = self.set.matches(&normalize(narration)).iter().next()?;
        Some(&self.patterns[first])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merchant(narration: &str) -> Option<String> {
        Categorizer::new(&[])
            .unwrap()
            .categorize(narration)
            .map(|p| p.merchant.clone())
    }

    #[test]
    fn seed_patterns_all_compile() {
        let seed = seed();
        assert!(seed.len() > 90);
        assert!(Categorizer::new(&[]).is_ok());
    }

    #[test]
    fn specific_rule_beats_general_rule() {
        assert_eq!(
            merchant("UPI-SWIGGY INSTAMART-SWIGGYINSTAMARTECOM @IC").as_deref(),
            Some("Swiggy Instamart")
        );
        assert_eq!(
            merchant("UPI-SWIGGY-UPISWIGGY@ICICI").as_deref(),
            Some("Swiggy")
        );
        assert_eq!(
            merchant("UPI-CREDPAYSWIGGY-CREDPAY.SWIGGY@AXISB").as_deref(),
            Some("Swiggy")
        );
        assert_eq!(
            merchant("AMAZON PRIME MEMBERSHIP").as_deref(),
            Some("Amazon Prime")
        );
        assert_eq!(merchant("UPI/P2M/1/AMAZON PAY").as_deref(), Some("Amazon"));
    }

    #[test]
    fn common_indian_debits_have_rules() {
        assert_eq!(
            merchant("CBDT/BANK REFERENCE NO:K1234567").as_deref(),
            Some("Income tax")
        );
        assert_eq!(
            merchant("TATAAIAPOLICY_C27 6891658").as_deref(),
            Some("Tata AIA")
        );
        assert_eq!(
            merchant("EMI 167416433 CHQ S1674164").as_deref(),
            Some("Loan EMI")
        );
        assert_eq!(
            merchant("Standing Instruction To Account 102").as_deref(),
            Some("Own transfer")
        );
        // Money coming in by NEFT or RTGS (salary, payouts) is income, not a person transfer.
        assert_eq!(merchant("NEFT CR-CITI0000006-SOME EMPLOYER LTD"), None);
        assert_eq!(merchant("RTGS CR-CITI0100000-SOME BROKER"), None);
        assert_eq!(
            merchant("NEFT DR-UTIB0003029-SOME PERSON").as_deref(),
            Some("Person transfer")
        );
        assert_eq!(merchant("UPI-MY EMIRATES SHOP"), None); // EMI inside a word is not a loan
    }

    #[test]
    fn broken_words_still_match() {
        assert_eq!(
            merchant("PAYMENT ON CRE D").as_deref(),
            Some("Credit card bill")
        );
        assert_eq!(
            merchant("UPI-AMERICAN EXPRESS-PAID VIA CR ED").as_deref(),
            Some("Credit card bill")
        );
    }

    #[test]
    fn person_payments_are_transfers_and_lookalikes_do_not_match() {
        assert_eq!(
            merchant("UPI-SOME PERSON-PAID VIA CRED").as_deref(),
            Some("Person transfer")
        );
        assert_eq!(
            merchant("UPI/P2A/123/SOME PERSON").as_deref(),
            Some("Person transfer")
        );
        assert_eq!(merchant("UPI-PREMIUM GOODS SHOP"), None);
        assert_eq!(merchant("UPI-SOLAR ENERGY"), None);
    }

    #[test]
    fn user_pattern_wins() {
        let mine = Pattern {
            id: 1,
            merchant: "My landlord".into(),
            category: "Rent".into(),
            regex: "JANESMITH".into(),
        };
        let c = Categorizer::new(&[mine]).unwrap();
        assert_eq!(
            c.categorize("UPI-JANE SMITH-SWIGGY").unwrap().merchant,
            "My landlord"
        );
    }

    #[test]
    fn suggestion_matches_its_narration_and_its_siblings() {
        for n in [
            "ACH D- HDFC BANK LTD 0012345",
            "UPI-A.B@UPI 99",
            "UPI/P2M (X)*",
        ] {
            let re = regex::Regex::new(&format!("(?i){}", suggest(n))).unwrap();
            assert!(re.is_match(&normalize(n)), "{n}");
        }
        let re =
            regex::Regex::new(&format!("(?i){}", suggest("UPI/P2M/607201205173/KREW 91"))).unwrap();
        assert!(re.is_match(&normalize("UPI/P2M/111122223333/KREW 91")));
    }

    #[test]
    fn bad_regex_is_rejected() {
        assert!(validate("(unclosed").is_err());
        assert!(validate("SWIGGY").is_ok());
    }
}
