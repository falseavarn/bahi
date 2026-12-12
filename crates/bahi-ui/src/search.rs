//! The Transactions search box. Plain words search narration, merchant, category and tags.
//! A word that starts with `-` is a filter, like `-amt:>500` or `-narration:swiggy`.
//! Write `\-` to search for a real dash at the start of a word. Values with spaces go in quotes.

use crate::data::{Data, Tx};

/// The filters, with a hint for each. Shown as suggestions while typing.
pub const PARAMS: [(&str, &str); 7] = [
    ("amt", "amount in rupees: 65, >500, <=100, 100..500"),
    ("narration", "text in the narration"),
    ("merchant", "text in the merchant"),
    ("category", "text in the category, or Uncategorized"),
    ("tag", "text in a tag"),
    ("date", "2026-11, >2026-11-15, 2026-01..2026-03"),
    ("type", "debit or credit"),
];

#[derive(Debug, PartialEq)]
enum Cmp<T> {
    Eq(T),
    Gt(T),
    Ge(T),
    Lt(T),
    Le(T),
    Range(T, T),
}

impl<T: PartialOrd> Cmp<T> {
    fn test(&self, v: &T) -> bool {
        match self {
            Cmp::Eq(a) => v == a,
            Cmp::Gt(a) => v > a,
            Cmp::Ge(a) => v >= a,
            Cmp::Lt(a) => v < a,
            Cmp::Le(a) => v <= a,
            Cmp::Range(a, b) => v >= a && v <= b,
        }
    }
}

/// `65`, `>65`, `>=65`, `<65`, `<=65` or `65..70`, with `parse` for each value.
fn cmp_of<T>(s: &str, parse: impl Fn(&str) -> Option<T>) -> Option<Cmp<T>> {
    if let Some((a, b)) = s.split_once("..") {
        return Some(Cmp::Range(parse(a)?, parse(b)?));
    }
    for (op, make) in [
        (">=", Cmp::Ge as fn(T) -> Cmp<T>),
        ("<=", Cmp::Le),
        (">", Cmp::Gt),
        ("<", Cmp::Lt),
    ] {
        if let Some(rest) = s.strip_prefix(op) {
            return Some(make(parse(rest)?));
        }
    }
    Some(Cmp::Eq(parse(s)?))
}

/// Rupees like "1,000.50" to paise.
fn paise(s: &str) -> Option<i64> {
    let s = s.replace(',', "");
    let v: f64 = s.trim().parse().ok()?;
    v.is_finite().then(|| (v * 100.0).round() as i64)
}

#[derive(Debug, PartialEq)]
enum Filter {
    Amt(Cmp<i64>),
    Narration(String),
    Merchant(String),
    Category(String),
    Tag(String),
    /// Compared on the first characters of "YYYY-MM-DD", as many as the value has.
    Date(Cmp<String>),
    Debit(bool),
}

#[derive(Debug, Default, PartialEq)]
pub struct Query {
    /// The plain words, joined by one space.
    free: String,
    filters: Vec<Filter>,
    /// Filters that could not be read. Shown to the user, and left out of the match.
    pub notes: Vec<String>,
    /// One per filter that was read, to show how the box was understood.
    pub chips: Vec<Chip>,
}

/// A filter as the person sees it, with the word that made it so it can be taken out of the box.
#[derive(Debug, PartialEq)]
pub struct Chip {
    pub label: String,
    word: String,
}

impl Chip {
    /// The box text without this filter.
    pub fn remove_from(&self, input: &str) -> String {
        let rest = input.replacen(&self.word, "", 1);
        rest.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

fn pretty(name: &str) -> &'static str {
    match name {
        "amt" | "amount" => "Amount",
        "narration" => "Narration",
        "merchant" => "Merchant",
        "category" | "cat" => "Category",
        "tag" => "Tag",
        "date" => "Date",
        _ => "Type",
    }
}

/// Split at spaces that are not inside quotes. Returns each word as written.
fn words(input: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quoted) = (None, false);
    for (i, c) in input.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        match (c.is_whitespace() && !quoted, start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push(&input[s..i]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(&input[s..]);
    }
    out
}

fn unquote(v: &str) -> String {
    v.replace('"', "")
}

pub fn parse(input: &str) -> Query {
    let mut q = Query::default();
    let mut free = Vec::new();
    for w in words(input) {
        let Some(rest) = w.strip_prefix('-').filter(|r| !r.is_empty()) else {
            // `\-text` is the text "-text". Any other word is plain.
            free.push(unquote(w.strip_prefix('\\').filter(|r| r.starts_with('-')).unwrap_or(w)));
            continue;
        };
        let Some((name, value)) = rest.split_once(':') else {
            q.notes.push(format!("-{rest} needs a value, like -{rest}:text. Write \\-{rest} to search for it."));
            continue;
        };
        let value = unquote(value);
        if value.is_empty() {
            continue; // still typing
        }
        let filter = match name.to_lowercase().as_str() {
            "amt" | "amount" => cmp_of(&value, paise).map(Filter::Amt),
            "narration" => Some(Filter::Narration(value.to_lowercase())),
            "merchant" => Some(Filter::Merchant(value.to_lowercase())),
            "category" | "cat" => Some(Filter::Category(value.to_lowercase())),
            "tag" => Some(Filter::Tag(value.to_lowercase())),
            "date" => cmp_of(&value, |s| (!s.is_empty()).then(|| s.to_string())).map(Filter::Date),
            "type" => match value.to_lowercase().chars().next() {
                Some('d') => Some(Filter::Debit(true)),
                Some('c') => Some(Filter::Debit(false)),
                _ => None,
            },
            _ => {
                q.notes.push(format!("-{name} is not a filter. Write \\-{name} to search for it."));
                continue;
            }
        };
        match filter {
            Some(f) => {
                q.filters.push(f);
                q.chips.push(Chip {
                    label: format!("{}: {value}", pretty(&name.to_lowercase())),
                    word: w.to_string(),
                });
            }
            None => q.notes.push(format!("Cannot read the value of -{name}:{value}.")),
        }
    }
    q.free = free.join(" ").to_lowercase();
    q
}

impl Query {
    pub fn matches(&self, t: &Tx) -> bool {
        let tags = t.all_tags();
        let free_ok = self.free.is_empty()
            || [
                Some(t.txn.narration.as_str()),
                t.merchant.as_deref(),
                t.category.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|f| f.to_lowercase().contains(&self.free))
            || tags.iter().any(|g| g.to_lowercase().contains(&self.free));
        free_ok
            && self.filters.iter().all(|f| match f {
                Filter::Amt(c) => c.test(&t.txn.amount.abs()),
                Filter::Narration(v) => t.txn.narration.to_lowercase().contains(v),
                Filter::Merchant(v) => t.merchant.as_deref().is_some_and(|m| m.to_lowercase().contains(v)),
                Filter::Category(v) => match t.category.as_deref() {
                    None => v == "uncategorized",
                    Some(c) => c.to_lowercase().contains(v),
                },
                Filter::Tag(v) => tags.iter().any(|g| g.to_lowercase().contains(v)),
                Filter::Date(c) => {
                    let d = t.txn.date.format("%Y-%m-%d").to_string();
                    let cut = |v: &String| d[..v.len().min(d.len())].to_string();
                    match c {
                        Cmp::Eq(v) => d.starts_with(v.as_str()),
                        Cmp::Gt(v) => cut(v) > *v,
                        Cmp::Ge(v) => cut(v) >= *v,
                        Cmp::Lt(v) => cut(v) < *v,
                        Cmp::Le(v) => cut(v) <= *v,
                        Cmp::Range(a, b) => cut(a) >= *a && cut(b) <= *b,
                    }
                }
                Filter::Debit(debit) => (t.txn.amount < 0) == *debit,
            })
    }

    #[cfg(test)]
    fn is_plain(&self) -> bool {
        self.filters.is_empty()
    }
}

/// Where the word being typed starts.
fn last_word_start(input: &str) -> usize {
    let open_quote = input.matches('"').count() % 2 == 1;
    if !open_quote && input.ends_with(char::is_whitespace) {
        return input.len(); // a new word has not started
    }
    words(input).last().map_or(input.len(), |w| w.as_ptr() as usize - input.as_ptr() as usize)
}

/// What a click on a suggestion does to the box: `label` is shown, `text` replaces the last word.
pub struct Suggestion {
    pub label: String,
    pub hint: String,
    pub text: String,
}

impl Suggestion {
    pub fn apply(&self, input: &mut String) {
        input.truncate(last_word_start(input));
        input.push_str(&self.text);
    }
}

fn quoted(v: &str) -> String {
    if v.contains(char::is_whitespace) { format!("\"{v}\"") } else { v.to_string() }
}

/// Filter names after a `-`, and values after `-name:`. At most 8, none when the word is plain.
pub fn suggest(input: &str, data: &Data) -> Vec<Suggestion> {
    if input.ends_with(char::is_whitespace) {
        return Vec::new();
    }
    let word = &input[last_word_start(input)..];
    let Some(rest) = word.strip_prefix('-') else {
        return Vec::new();
    };
    let Some((name, partial)) = rest.split_once(':') else {
        let p = rest.to_lowercase();
        return PARAMS
            .iter()
            .filter(|(n, _)| n.starts_with(&p) && *n != p)
            .map(|(n, h)| Suggestion { label: format!("-{n}:"), hint: h.to_string(), text: format!("-{n}:") })
            .collect();
    };
    let p = partial.replace('"', "").to_lowercase();
    let name = name.to_lowercase();
    let mut values: Vec<String> = match name.as_str() {
        "category" | "cat" => {
            let mut v = vec!["Uncategorized".to_string()];
            v.extend(data.categories.iter().map(|c| c.0.clone()));
            v
        }
        "tag" => data.tags.iter().map(|t| t.0.clone()).collect(),
        "merchant" => data.txs.iter().filter_map(|t| t.merchant.clone()).collect(),
        "type" => vec!["debit".into(), "credit".into()],
        "amt" | "amount" if p.is_empty() => vec![">1000".into(), "<500".into(), "100..500".into()],
        "date" => data.txs.iter().map(|t| t.txn.date.format("%Y-%m").to_string()).collect(),
        _ => Vec::new(),
    };
    if name == "date" {
        values.sort_by(|a, b| b.cmp(a)); // newest month first
    } else {
        values.sort_by_key(|v| v.to_lowercase());
    }
    values.dedup();
    values
        .into_iter()
        .filter(|v| v.to_lowercase().contains(&p) && v.to_lowercase() != p)
        .take(8)
        .map(|v| Suggestion { label: v.clone(), hint: String::new(), text: format!("-{name}:{} ", quoted(&v)) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_are_plain() {
        let q = parse("big  bazaar");
        assert!(q.is_plain() && q.notes.is_empty());
        assert_eq!(q.free, "big bazaar");
    }

    #[test]
    fn filters_are_read() {
        let q = parse("-amt:65 -narration:Sendhoor lunch");
        assert_eq!(q.filters, vec![Filter::Amt(Cmp::Eq(6500)), Filter::Narration("sendhoor".into())]);
        assert_eq!(q.free, "lunch");
        let q = parse(r#"-category:"Food & Drink" -date:2026-01..2026-03"#);
        assert_eq!(q.filters[0], Filter::Category("food & drink".into()));
        assert_eq!(q.filters[1], Filter::Date(Cmp::Range("2026-01".into(), "2026-03".into())));
    }

    #[test]
    fn a_backslash_escapes_the_dash() {
        let q = parse(r"\-text a-b");
        assert!(q.is_plain() && q.notes.is_empty());
        assert_eq!(q.free, "-text a-b");
    }

    #[test]
    fn bad_filters_leave_a_note() {
        assert_eq!(parse("-text").notes.len(), 1);
        assert_eq!(parse("-nope:x").notes.len(), 1);
        assert_eq!(parse("-amt:abc").notes.len(), 1);
        assert!(parse("-amt:").notes.is_empty()); // still typing
    }

    #[test]
    fn a_chip_takes_its_filter_out_of_the_box() {
        let q = parse("lunch -amt:>500 -tag:work");
        assert_eq!(q.chips[0].label, "Amount: >500");
        assert_eq!(q.chips[0].remove_from("lunch -amt:>500 -tag:work"), "lunch -tag:work");
    }

    #[test]
    fn comparisons() {
        assert!(Cmp::Gt(5).test(&6) && !Cmp::Gt(5).test(&5));
        assert!(Cmp::Range(1, 3).test(&3));
        assert_eq!(cmp_of(">=1,000.5", paise), Some(Cmp::Ge(100050)));
    }

    #[test]
    fn last_word() {
        assert_eq!(last_word_start("a -b:c"), 2);
        assert_eq!(last_word_start(r#"a -b:"c d"#), 2);
        assert_eq!(last_word_start("a "), 2);
    }
}
