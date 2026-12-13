//! Tags are free labels on a row, on top of its category: category Food, tag "team lunch".
//! A row can have many. The user adds them by hand, and rules add them by pattern.
//!
//! A tag keeps its case and its special characters, with single spaces. "Work" and "work" are two tags.

pub const MAX_LEN: usize = 40;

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

/// "  Team   Lunch " becomes "Team Lunch". `None` for an empty tag or a long one.
pub fn normalize(tag: &str) -> Option<String> {
    let t = tag.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty() && t.chars().count() <= MAX_LEN).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_normalized() {
        assert_eq!(normalize("  Team   Lunch ").as_deref(), Some("Team Lunch"));
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("R&D, Q1 #2").as_deref(), Some("R&D, Q1 #2"));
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
}
