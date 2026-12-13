//! Rules and the sorter. A rule takes the rows of its patterns (merchants) through a flow of
//! steps. A step adds a category and tags, or branches on a condition (amount, debit or credit,
//! narration, date) into a "yes" and a "no" flow. The steps of a flow run top to bottom.
//!
//! A row goes through every rule, in the order of the list. The first category a row gets stays.
//! Every tag it gets is added.

use crate::{
    Txn,
    filter::RuleFilter,
    patterns::{self, Pattern},
};
use regex::RegexSet;
use serde::{Deserialize, Serialize};

/// One box of a rule's flow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Step {
    /// Give a category ('' for none) and tags.
    Add {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        category: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
    },
    /// Rows that fit `when`, like `-amt:>500 -type:debit`, take `yes`. The others take `no`.
    If {
        when: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        yes: Vec<Step>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        no: Vec<Step>,
    },
}

impl Step {
    /// The flow of a plain rule: one condition (or none), one result.
    pub fn simple(when: &str, category: &str, tags: &[String]) -> Vec<Step> {
        let add = Step::Add {
            category: category.into(),
            tags: tags.to_vec(),
        };
        match when.trim() {
            "" => vec![add],
            when => vec![Step::If {
                when: when.into(),
                yes: vec![add],
                no: vec![],
            }],
        }
    }
}

/// Every category and tag some box of the flow gives, and every condition. Each once, in the
/// order of the boxes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Gives {
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub conditions: Vec<String>,
}

pub fn gives(steps: &[Step]) -> Gives {
    fn walk(steps: &[Step], out: &mut Gives) {
        let put = |list: &mut Vec<String>, v: &String| {
            if !v.is_empty() && !list.contains(v) {
                list.push(v.clone());
            }
        };
        for s in steps {
            match s {
                Step::Add { category, tags } => {
                    put(&mut out.categories, category);
                    tags.iter().for_each(|t| put(&mut out.tags, t));
                }
                Step::If { when, yes, no } => {
                    put(&mut out.conditions, when);
                    walk(yes, out);
                    walk(no, out);
                }
            }
        }
    }
    let mut out = Gives::default();
    walk(steps, &mut out);
    out
}

/// Change every box that gives something, then drop the boxes that give nothing.
pub fn edit_adds(steps: &mut Vec<Step>, f: &mut impl FnMut(&mut String, &mut Vec<String>)) {
    for s in steps.iter_mut() {
        match s {
            Step::Add { category, tags } => f(category, tags),
            Step::If { yes, no, .. } => {
                edit_adds(yes, f);
                edit_adds(no, f);
            }
        }
    }
    prune(steps);
}

/// Drop the boxes that give nothing: an empty result, or a branch with nothing on either side.
pub fn prune(steps: &mut Vec<Step>) {
    for s in steps.iter_mut() {
        if let Step::If { yes, no, .. } = s {
            prune(yes);
            prune(no);
        }
    }
    steps.retain(|s| match s {
        Step::Add { category, tags } => !category.is_empty() || !tags.is_empty(),
        Step::If { yes, no, .. } => !yes.is_empty() || !no.is_empty(),
    });
}

#[derive(Serialize, Deserialize)]
struct Flow {
    #[serde(default)]
    steps: Vec<Step>,
}

/// The flow as the store keeps it.
pub fn to_text(steps: &[Step]) -> String {
    toml::to_string(&Flow {
        steps: steps.to_vec(),
    })
    .expect("a flow is plain data")
}

pub fn from_text(text: &str) -> Result<Vec<Step>, String> {
    toml::from_str::<Flow>(text)
        .map(|f| f.steps)
        .map_err(|e| format!("a rule cannot be read: {e}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// 0 for a built-in rule that is not stored yet.
    pub id: i64,
    /// The ids of the patterns the rule takes. A row needs one of them.
    pub patterns: Vec<i64>,
    /// The flow a row of those patterns goes through.
    pub steps: Vec<Step>,
    /// Came with the app. Changing it makes it the user's.
    pub builtin: bool,
}

/// The built-in patterns and the rule for each, with ids 1, 2, 3 and so on. The store keeps its
/// own ids. This is for tests and for a first look at what a narration gets.
pub fn builtin() -> (Vec<Pattern>, Vec<Rule>) {
    let mut groups = Vec::new();
    let mut rules = Vec::new();
    for (i, s) in patterns::seed().into_iter().enumerate() {
        let id = i as i64 + 1;
        groups.push(Pattern {
            id,
            label: s.merchant,
            regexes: vec![s.regex],
            builtin: true,
        });
        rules.push(Rule {
            id,
            patterns: vec![id],
            steps: Step::simple("", &s.category, &[]),
            builtin: true,
        });
    }
    (groups, rules)
}

/// What the rules decide for one row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sorted {
    pub merchant: Option<String>,
    /// `None` is Uncategorized.
    pub category: Option<String>,
    /// Sorted, each once.
    pub tags: Vec<String>,
}

struct Compiled {
    groups: Vec<usize>,
    steps: Vec<Node>,
}

/// A step with its condition parsed.
enum Node {
    Add {
        category: String,
        tags: Vec<String>,
    },
    If {
        when: RuleFilter,
        yes: Vec<Node>,
        no: Vec<Node>,
    },
}

fn compile(steps: &[Step]) -> Result<Vec<Node>, String> {
    steps
        .iter()
        .map(|s| {
            Ok(match s {
                Step::Add { category, tags } => Node::Add {
                    category: category.clone(),
                    tags: tags.clone(),
                },
                Step::If { when, yes, no } => Node::If {
                    when: RuleFilter::parse(when)?,
                    yes: compile(yes)?,
                    no: compile(no)?,
                },
            })
        })
        .collect()
}

fn run(steps: &[Node], t: &Txn, out: &mut Sorted) {
    for s in steps {
        match s {
            Node::Add { category, tags } => {
                if out.category.is_none() && !category.is_empty() {
                    out.category = Some(category.clone());
                }
                out.tags.extend(tags.iter().cloned());
            }
            Node::If { when, yes, no } => run(if when.matches(t) { yes } else { no }, t, out),
        }
    }
}

pub struct Sorter {
    groups: Vec<Pattern>,
    sets: Vec<RegexSet>,
    rules: Vec<Compiled>,
}

impl Sorter {
    /// Patterns in match order (the first match gives the merchant) and rules in list order.
    /// A rule with none of its patterns here is left out.
    pub fn new(groups: &[Pattern], rules: &[Rule]) -> Result<Sorter, String> {
        let sets = groups
            .iter()
            .map(|g| {
                RegexSet::new(g.regexes.iter().map(|r| format!("(?i){r}")))
                    .map_err(|e| format!("pattern \"{}\": {e}", g.label))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut compiled = Vec::new();
        for r in rules {
            let at: Vec<usize> = (0..groups.len())
                .filter(|i| r.patterns.contains(&groups[*i].id))
                .collect();
            if at.is_empty() {
                continue;
            }
            compiled.push(Compiled {
                groups: at,
                steps: compile(&r.steps)?,
            });
        }
        Ok(Sorter {
            groups: groups.to_vec(),
            sets,
            rules: compiled,
        })
    }

    pub fn builtin() -> Sorter {
        let (g, r) = builtin();
        Sorter::new(&g, &r).expect("built-in patterns compile")
    }

    /// The first pattern that matches the narration.
    pub fn merchant(&self, narration: &str) -> Option<&Pattern> {
        let text = patterns::normalize(narration);
        self.sets
            .iter()
            .position(|s| s.is_match(&text))
            .map(|i| &self.groups[i])
    }

    pub fn sort(&self, t: &Txn) -> Sorted {
        let text = patterns::normalize(&t.narration);
        let hit: Vec<bool> = self.sets.iter().map(|s| s.is_match(&text)).collect();
        let mut out = Sorted {
            merchant: hit
                .iter()
                .position(|h| *h)
                .map(|i| self.groups[i].label.clone()),
            ..Sorted::default()
        };
        for c in &self.rules {
            if c.groups.iter().any(|&g| hit[g]) {
                run(&c.steps, t, &mut out);
            }
        }
        out.tags.sort();
        out.tags.dedup();
        out
    }
}

/// Does a row fit a pattern (its regexes) and a rule filter? For the preview of a rule that is
/// not stored yet.
pub struct Probe {
    set: RegexSet,
    filter: RuleFilter,
}

impl Probe {
    pub fn new(regexes: &[String], filter: &str) -> Result<Probe, String> {
        let set =
            RegexSet::new(regexes.iter().map(|r| format!("(?i){r}"))).map_err(|e| e.to_string())?;
        Ok(Probe {
            set,
            filter: RuleFilter::parse(filter)?,
        })
    }

    pub fn matches(&self, t: &Txn) -> bool {
        self.set.is_match(&patterns::normalize(&t.narration)) && self.filter.matches(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn txn(narration: &str, amount: i64) -> Txn {
        Txn {
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            narration: narration.into(),
            reference: String::new(),
            amount,
            balance: 0,
        }
    }

    fn group(id: i64, label: &str, regex: &str) -> Pattern {
        Pattern {
            id,
            label: label.into(),
            regexes: vec![regex.into()],
            builtin: false,
        }
    }

    fn rule(id: i64, pattern: i64, filter: &str, category: &str, tags: &[&str]) -> Rule {
        Rule {
            id,
            patterns: vec![pattern],
            steps: Step::simple(
                filter,
                category,
                &tags.iter().map(|t| t.to_string()).collect::<Vec<_>>(),
            ),
            builtin: false,
        }
    }

    #[test]
    fn built_in_rules_sort_a_known_merchant() {
        let s = Sorter::builtin();
        let r = s.sort(&txn("UPI-SWIGGY-UPISWIGGY@ICICI", -500));
        assert_eq!(r.merchant.as_deref(), Some("Swiggy"));
        assert_eq!(r.category.as_deref(), Some("Food"));
        let r = s.sort(&txn("UPI-SOME SHOP-XYZ", -500));
        assert_eq!(r, Sorted::default());
    }

    #[test]
    fn first_rule_with_a_category_wins_and_tags_add_up() {
        let g = [group(1, "Cafe", "CAFEX")];
        let s = Sorter::new(
            &g,
            &[
                rule(1, 1, "-amt:>500", "Treats", &["big"]),
                rule(2, 1, "", "Food", &["work", "lunch"]),
                rule(3, 1, "", "", &["work"]),
            ],
        )
        .unwrap();
        let big = s.sort(&txn("UPI-CAFEX-1", -90_000));
        assert_eq!(big.category.as_deref(), Some("Treats"));
        assert_eq!(big.tags, ["big", "lunch", "work"]);
        let small = s.sort(&txn("UPI-CAFEX-1", -9_000));
        assert_eq!(small.category.as_deref(), Some("Food"));
        assert_eq!(small.tags, ["lunch", "work"]);
        // A row that no rule picks stays Uncategorized, but still has its merchant.
        let other = Sorter::new(&g, &[rule(1, 1, "-type:credit", "Refund", &[])]).unwrap();
        let r = other.sort(&txn("CAFEX", -100));
        assert_eq!((r.merchant.as_deref(), r.category), (Some("Cafe"), None));
    }

    #[test]
    fn a_group_matches_on_any_of_its_regexes() {
        let mut g = group(1, "Mom", "MOMBANK");
        g.regexes.push("DIKSHAW".into());
        let s = Sorter::new(&[g], &[rule(1, 1, "", "Family", &[])]).unwrap();
        assert_eq!(
            s.sort(&txn("a DIKSHAW b", -1)).category.as_deref(),
            Some("Family")
        );
        assert_eq!(
            s.sort(&txn("a MOM BANK b", -1)).category.as_deref(),
            Some("Family")
        );
    }

    #[test]
    fn a_flow_branches_and_runs_on_after_the_branch() {
        let add = |category: &str, tag: &str| Step::Add {
            category: category.into(),
            tags: vec![tag.to_string()],
        };
        let steps = vec![
            Step::If {
                when: "-amt:>500".into(),
                yes: vec![
                    add("Treats", "big"),
                    Step::If {
                        when: "-type:credit".into(),
                        yes: vec![add("", "back")],
                        no: vec![],
                    },
                ],
                no: vec![add("Food", "small")],
            },
            add("Other", "seen"),
        ];
        let mut r = rule(1, 1, "", "x", &[]);
        r.steps = steps.clone();
        let s = Sorter::new(&[group(1, "Cafe", "CAFEX")], &[r]).unwrap();
        let out = |amount| {
            let x = s.sort(&txn("CAFEX", amount));
            (x.category.unwrap(), x.tags.join(" "))
        };
        assert_eq!(out(-90_000), ("Treats".into(), "big seen".into()));
        assert_eq!(out(90_000), ("Treats".into(), "back big seen".into()));
        assert_eq!(out(-100), ("Food".into(), "seen small".into()));
        assert_eq!(from_text(&to_text(&steps)).unwrap(), steps);
    }

    #[test]
    fn a_rule_takes_any_of_its_patterns() {
        let g = [group(1, "Cafe", "CAFEX"), group(2, "Bar", "BARX")];
        let mut both = rule(1, 1, "", "Out", &[]);
        both.patterns = vec![1, 2];
        let s = Sorter::new(&g, &[both]).unwrap();
        for n in ["CAFEX", "BARX"] {
            assert_eq!(s.sort(&txn(n, -1)).category.as_deref(), Some("Out"));
        }
        assert_eq!(s.sort(&txn("OTHER", -1)).category, None);
    }

    #[test]
    fn a_probe_checks_pattern_and_filter() {
        let p = Probe::new(&["CAFEX".into()], "-amt:>500").unwrap();
        assert!(p.matches(&txn("UPI-CAFEX-1", -90_000)));
        assert!(!p.matches(&txn("UPI-CAFEX-1", -9_000)));
        assert!(!p.matches(&txn("OTHER", -90_000)));
        assert!(Probe::new(&["(".into()], "").is_err());
    }

    #[test]
    fn bad_regex_or_filter_is_refused() {
        assert!(Sorter::new(&[group(1, "X", "(")], &[]).is_err());
        let g = [group(1, "X", "X")];
        assert!(Sorter::new(&g, &[rule(1, 1, "-tag:a", "C", &[])]).is_err());
    }
}
