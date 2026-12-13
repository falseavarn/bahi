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

/// One box of a rule's flow. `P` names a pattern: its id in the store, its label in a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Step<P = i64> {
    /// Give a category ('' for none) and tags.
    Add {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        category: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
    },
    /// Rows that fit take `yes`, the others take `no`. A row fits when it matches one of
    /// `patterns` (any row when there are none) and `when`, like `-amt:>500 -type:debit`.
    If {
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        patterns: Vec<P>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        when: String,
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        yes: Vec<Step<P>>,
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        no: Vec<Step<P>>,
    },
}

impl<P> Step<P> {
    /// The flow of a plain rule: one condition (or none), one result.
    pub fn simple(when: &str, category: &str, tags: &[String]) -> Vec<Step<P>> {
        let add = Step::Add {
            category: category.into(),
            tags: tags.to_vec(),
        };
        match when.trim() {
            "" => vec![add],
            when => vec![Step::If {
                patterns: vec![],
                when: when.into(),
                yes: vec![add],
                no: vec![],
            }],
        }
    }
}

/// The flow with its patterns named another way. `f` gives `None` for a pattern that is gone.
/// An If box whose patterns are all gone can match no row, so its "no" boxes take its place.
pub fn map_patterns<P, Q: PartialEq>(
    steps: &[Step<P>],
    f: &impl Fn(&P) -> Option<Q>,
) -> Vec<Step<Q>> {
    let mut out = Vec::new();
    for s in steps {
        match s {
            Step::Add { category, tags } => out.push(Step::Add {
                category: category.clone(),
                tags: tags.clone(),
            }),
            Step::If {
                patterns,
                when,
                yes,
                no,
            } => {
                let mut to: Vec<Q> = Vec::new();
                for q in patterns.iter().filter_map(f) {
                    if !to.contains(&q) {
                        to.push(q);
                    }
                }
                if to.is_empty() && !patterns.is_empty() {
                    out.extend(map_patterns(no, f));
                } else {
                    out.push(Step::If {
                        patterns: to,
                        when: when.clone(),
                        yes: map_patterns(yes, f),
                        no: map_patterns(no, f),
                    });
                }
            }
        }
    }
    out
}

/// Every category and tag some box of the flow gives, and every condition and pattern its If
/// boxes test. Each once, in the order of the boxes.
#[derive(Debug, PartialEq, Eq)]
pub struct Gives<P = i64> {
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub conditions: Vec<String>,
    pub patterns: Vec<P>,
}

pub fn gives<P: Clone + PartialEq>(steps: &[Step<P>]) -> Gives<P> {
    fn put<T: Clone + PartialEq>(list: &mut Vec<T>, v: &T) {
        if !list.contains(v) {
            list.push(v.clone());
        }
    }
    fn walk<P: Clone + PartialEq>(steps: &[Step<P>], out: &mut Gives<P>) {
        for s in steps {
            match s {
                Step::Add { category, tags } => {
                    if !category.is_empty() {
                        put(&mut out.categories, category);
                    }
                    tags.iter().for_each(|t| put(&mut out.tags, t));
                }
                Step::If {
                    patterns,
                    when,
                    yes,
                    no,
                } => {
                    patterns.iter().for_each(|p| put(&mut out.patterns, p));
                    if !when.is_empty() {
                        put(&mut out.conditions, when);
                    }
                    walk(yes, out);
                    walk(no, out);
                }
            }
        }
    }
    let mut out = Gives {
        categories: vec![],
        tags: vec![],
        conditions: vec![],
        patterns: vec![],
    };
    walk(steps, &mut out);
    out
}

/// Change every box that gives something, then drop the boxes that give nothing.
pub fn edit_adds<P>(steps: &mut Vec<Step<P>>, f: &mut impl FnMut(&mut String, &mut Vec<String>)) {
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

/// Does a flow leave some rows out? It does with patterns, or when every top box is an If box
/// (the params of the Filter box are one). Else it would give its result to every row.
pub fn narrowed<P>(patterns: &[P], steps: &[Step<P>]) -> bool {
    !patterns.is_empty() || steps.iter().all(|s| matches!(s, Step::If { .. }))
}

/// Drop the boxes that give nothing: an empty result, or a branch with nothing on either side.
pub fn prune<P>(steps: &mut Vec<Step<P>>) {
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
    /// What the user calls the flow. '' when not named.
    pub name: String,
    /// The ids of the patterns the rule takes. A row needs one of them.
    pub patterns: Vec<i64>,
    /// The flow a row of those patterns goes through.
    pub steps: Vec<Step>,
    /// A system flow: it came with the app. The user's flows run before it.
    pub builtin: bool,
    /// Disabled: it sorts no row.
    pub off: bool,
    /// A system flow that the user edited. It can be restored.
    pub changed: bool,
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
            name: String::new(),
            patterns: vec![id],
            steps: Step::simple("", &s.category, &[]),
            builtin: true,
            off: false,
            changed: false,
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
        /// Indices into the sorter's patterns. `any` is set when the box names no pattern.
        groups: Vec<usize>,
        any: bool,
        when: RuleFilter,
        yes: Vec<Node>,
        no: Vec<Node>,
    },
}

fn compile(steps: &[Step], all: &[Pattern]) -> Result<Vec<Node>, String> {
    steps
        .iter()
        .map(|s| {
            Ok(match s {
                Step::Add { category, tags } => Node::Add {
                    category: category.clone(),
                    tags: tags.clone(),
                },
                Step::If {
                    patterns,
                    when,
                    yes,
                    no,
                } => Node::If {
                    groups: (0..all.len())
                        .filter(|i| patterns.contains(&all[*i].id))
                        .collect(),
                    any: patterns.is_empty(),
                    when: RuleFilter::parse(when)?,
                    yes: compile(yes, all)?,
                    no: compile(no, all)?,
                },
            })
        })
        .collect()
}

/// `hit[i]` says that pattern `i` matches the row.
fn run(steps: &[Node], t: &Txn, hit: &[bool], out: &mut Sorted) {
    for s in steps {
        match s {
            Node::Add { category, tags } => {
                if out.category.is_none() && !category.is_empty() {
                    out.category = Some(category.clone());
                }
                out.tags.extend(tags.iter().cloned());
            }
            Node::If {
                groups,
                any,
                when,
                yes,
                no,
            } => {
                let fits = (*any || groups.iter().any(|&g| hit[g])) && when.matches(t);
                run(if fits { yes } else { no }, t, hit, out);
            }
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
        for r in rules.iter().filter(|r| !r.off) {
            let at: Vec<usize> = (0..groups.len())
                .filter(|i| r.patterns.contains(&groups[*i].id))
                .collect();
            // A rule with no pattern takes every row. Its boxes do the choosing.
            if at.is_empty() && !r.patterns.is_empty() {
                continue;
            }
            compiled.push(Compiled {
                groups: at,
                steps: compile(&r.steps, groups)?,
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
            if c.groups.is_empty() || c.groups.iter().any(|&g| hit[g]) {
                run(&c.steps, t, &hit, &mut out);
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
            name: String::new(),
            patterns: vec![pattern],
            steps: Step::simple(
                filter,
                category,
                &tags.iter().map(|t| t.to_string()).collect::<Vec<_>>(),
            ),
            builtin: false,
            off: false,
            changed: false,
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
                patterns: vec![],
                when: "-amt:>500".into(),
                yes: vec![
                    add("Treats", "big"),
                    Step::If {
                        patterns: vec![],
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
    fn an_if_box_splits_the_patterns_of_a_rule() {
        let tag = |p: i64, t: &str| Step::If {
            patterns: vec![p],
            when: String::new(),
            yes: Step::simple("", "", &[t.to_string()]),
            no: vec![],
        };
        let mut r = rule(1, 1, "", "", &[]);
        r.patterns = vec![1, 2, 3];
        r.steps = Step::simple("", "Rent", &[]);
        r.steps
            .extend([tag(1, "rent"), tag(2, "cook"), tag(3, "net")]);
        let g = [
            group(1, "R", "RENT"),
            group(2, "C", "COOK"),
            group(3, "N", "NET"),
        ];
        let s = Sorter::new(&g, &[r.clone()]).unwrap();
        for (n, t) in [("RENT", "rent"), ("COOK", "cook"), ("NET", "net")] {
            let x = s.sort(&txn(n, -1));
            assert_eq!(
                (x.category.as_deref(), x.tags),
                (Some("Rent"), vec![t.to_string()])
            );
        }
        // A pattern that is gone can match nothing, so its box leaves.
        let left = map_patterns(&r.steps, &|p| (*p != 2).then_some(*p));
        assert_eq!(left.len(), 3);
        assert_eq!(gives(&left).patterns, [1, 3]);
        r.off = true;
        let s = Sorter::new(&g, &[r]).unwrap();
        assert_eq!(s.sort(&txn("RENT", -1)).category, None);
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
