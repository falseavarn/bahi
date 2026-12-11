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
    /// Empty for a pattern that only adds tags. Such a pattern does not categorize.
    pub category: String,
    pub regex: String,
    /// Came with the app. Changing it makes it the user's.
    pub builtin: bool,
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
                builtin: true,
            }
        })
        .collect()
}

/// Every category a rule can give, sorted: the user's first, with the built-in ones.
pub fn categories(user: &[Pattern]) -> Vec<String> {
    let mut v: Vec<String> = user
        .iter()
        .map(|p| p.category.clone())
        .chain(seed().into_iter().map(|p| p.category))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// A first guess at the merchant name for a narration no rule knows: the first part of the
/// narration that has real letters, without bank words like UPI or NEFT, in title case.
pub fn guess_merchant(narration: &str) -> String {
    const NOISE: [&str; 12] = [
        "UPI", "IMPS", "NEFT", "RTGS", "POS", "ECOM", "P2A", "P2M", "ACH", "ATM", "PAID", "VIA",
    ];
    narration
        .split(['/', '-', '@', ':'])
        .map(str::trim)
        .find(|part| {
            let letters = part.chars().filter(|c| c.is_alphabetic()).count();
            letters >= 3
                && part
                    .split_whitespace()
                    .any(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 4)
                && part.chars().filter(|c| c.is_ascii_digit()).count() <= letters
                && !NOISE.contains(&part.to_uppercase().as_str())
        })
        .map(|part| {
            part.split_whitespace()
                .take(3)
                .map(|w| {
                    let mut c = w.chars();
                    c.next().map_or(String::new(), |f| {
                        f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()
                    })
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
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
        let all: Vec<Pattern> = user.iter().cloned().chain(seed()).collect();
        Self::from_all(&all)
    }

    /// Every pattern, in the order given: the first match wins. A pattern with no category
    /// is left out, because it only adds tags.
    pub fn from_all(all: &[Pattern]) -> Result<Categorizer, String> {
        let patterns: Vec<Pattern> = all
            .iter()
            .filter(|p| !p.category.is_empty())
            .cloned()
            .collect();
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
    fn merchant_guess_skips_bank_words() {
        assert_eq!(
            guess_merchant("UPI-RAMESH KUMAR STORES-RAMESH@YBL-1234"),
            "Ramesh Kumar Stores"
        );
        assert_eq!(
            guess_merchant("UPI/P2A/4567890123/Anil Traders/HDFC"),
            "Anil Traders"
        );
        assert_eq!(guess_merchant("1234567890"), "");
        assert_eq!(
            guess_merchant("ACH D- HDFC BANK LTD-483203304"),
            "Hdfc Bank Ltd"
        );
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
            builtin: false,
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
