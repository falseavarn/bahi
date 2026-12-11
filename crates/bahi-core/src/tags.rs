//! Tags are free labels on a row, on top of its category: category Food, tag "team lunch".
//! A row can have many. The user adds them by hand, and tag rules add them by narration.
//!
//! A tag is stored in lower case with single spaces. It cannot hold a comma.

use regex::RegexSet;

pub const MAX_LEN: usize = 40;

/// Ideas shown to the user: a tag and what it is for. Nothing is applied until the user picks one.
pub const PRESETS: [(&str, &str); 16] = [
    ("team lunch", "Meals with colleagues"),
    ("work", "Spent for your job or business"),
    ("reimbursable", "Someone will pay you back"),
    ("tax deductible", "Keep for your tax filing"),
    ("gift", "For a birthday, wedding or festival"),
    ("trip", "Travel, stay and food on a journey"),
    ("family", "For parents, partner or children"),
    ("kids", "School, toys and activities"),
    ("health", "Doctor, medicine and tests"),
    ("one-off", "Not a regular expense"),
    ("shared", "Split with friends or flatmates"),
    ("emergency", "Unplanned and urgent"),
    ("date night", "Dinner, movies and outings"),
    ("home", "Repairs, furniture and upkeep"),
    ("commute", "Daily travel to work"),
    ("treat", "Something nice for yourself"),
];

/// Preset colors for the color picker: name and hex. The user can pick any other color too.
pub const COLORS: [(&str, &str); 12] = [
    ("Ember", "#F4623A"),
    ("Orange", "#E8913A"),
    ("Gold", "#C9972B"),
    ("Lime", "#8DB33A"),
    ("Green", "#3FA66B"),
    ("Teal", "#2E8B7A"),
    ("Sky", "#4C9BE8"),
    ("Blue", "#2F6F8F"),
    ("Plum", "#9B6BB5"),
    ("Rose", "#D2607E"),
    ("Brown", "#8A5A44"),
    ("Slate", "#7A8696"),
];

/// The color to suggest for a new tag: the first preset that no tag uses yet. When every preset
/// is taken, the one used least, so colors repeat as evenly as they can.
pub fn suggest_color(used: &[String]) -> &'static str {
    let count = |c: &str| used.iter().filter(|u| u.eq_ignore_ascii_case(c)).count();
    COLORS
        .iter()
        .map(|(_, c)| *c)
        .min_by_key(|c| count(c))
        .unwrap_or(COLORS[0].1)
}

/// "#F4623A" to its three parts. Only the six-digit form is accepted.
pub fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((p(0)?, p(2)?, p(4)?))
}

/// The upper-case hex form of a color.
pub fn hex((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// A regex on the narration (written like a pattern: capitals, no spaces) and the tag it adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRule {
    pub id: i64,
    pub tag: String,
    pub regex: String,
}

/// "  Team   Lunch " becomes "team lunch". `None` for an empty tag, a long one, or one with a comma.
pub fn normalize(tag: &str) -> Option<String> {
    let t = tag
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    (!t.is_empty() && t.chars().count() <= MAX_LEN && !t.contains([',', '\n'])).then_some(t)
}

pub struct TagRules {
    rules: Vec<TagRule>,
    set: RegexSet,
}

impl TagRules {
    pub fn new(rules: &[TagRule]) -> Result<TagRules, String> {
        let set = RegexSet::new(rules.iter().map(|r| format!("(?i){}", r.regex)))
            .map_err(|e| e.to_string())?;
        Ok(TagRules {
            rules: rules.to_vec(),
            set,
        })
    }

    /// Every tag whose rule matches, sorted, each once.
    pub fn tags_for(&self, narration: &str) -> Vec<String> {
        let text = crate::patterns::normalize(narration);
        let mut v: Vec<String> = self
            .set
            .matches(&text)
            .iter()
            .map(|i| self.rules[i].tag.clone())
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_normalized() {
        assert_eq!(normalize("  Team   Lunch ").as_deref(), Some("team lunch"));
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("a,b"), None);
        assert_eq!(normalize(&"x".repeat(41)), None);
    }

    #[test]
    fn colors_round_trip() {
        assert_eq!(parse_color("#f4623a"), Some((0xF4, 0x62, 0x3A)));
        assert_eq!(hex((0xF4, 0x62, 0x3A)), "#F4623A");
        for (_, c) in COLORS {
            assert_eq!(hex(parse_color(c).unwrap()), c);
        }
        for bad in ["F4623A", "#F46", "#GGGGGG", "#F4623A0", ""] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }

    #[test]
    fn new_tags_get_the_next_unused_color() {
        assert_eq!(suggest_color(&[]), "#F4623A");
        assert_eq!(suggest_color(&["#f4623a".into()]), "#E8913A");
        let all: Vec<String> = COLORS.iter().map(|(_, c)| c.to_string()).collect();
        assert_eq!(suggest_color(&all), "#F4623A");
        let mut more = all.clone();
        more.push("#F4623A".into());
        assert_eq!(suggest_color(&more), "#E8913A");
    }

    #[test]
    fn presets_are_valid_tags() {
        for (tag, hint) in PRESETS {
            assert_eq!(normalize(tag).as_deref(), Some(tag));
            assert!(!hint.is_empty());
        }
    }

    #[test]
    fn rules_add_every_matching_tag_once() {
        let r = |id, tag: &str, regex: &str| TagRule {
            id,
            tag: tag.into(),
            regex: regex.into(),
        };
        let rules = TagRules::new(&[
            r(1, "office", "SWIGGY"),
            r(2, "team lunch", "SWIGGY"),
            r(3, "office", "ZOMATO"),
        ])
        .unwrap();
        assert_eq!(rules.tags_for("UPI-Swiggy-1"), ["office", "team lunch"]);
        assert!(rules.tags_for("rent").is_empty());
        assert!(TagRules::new(&[r(1, "x", "(")]).is_err());
    }
}
