//! Store functions for patterns, rules, categories, tags and the category and tags of a row.
//!
//! A row keeps its own category (`txns.category`, NULL is Uncategorized) and its tags
//! (`txn_tags`). Rules fill them in. A row that the user changed by hand (`txns.edited`) is left
//! alone by rules. `apply_rules(true)` and `Edit::Reset` run only the user's rules on it.

use crate::{
    Txn, patterns,
    patterns::Pattern,
    rules::{self, Rule, Sorter, Step},
    store::{Edit, Store},
    tags,
};
use chrono::NaiveDate;
use rusqlite::params;
use std::collections::HashMap;

type DbResult<T> = rusqlite::Result<T>;
type Res<T> = Result<T, String>;

fn db(e: rusqlite::Error) -> String {
    e.to_string()
}

/// A row as stored: its category, hand-edit flag and tags.
#[derive(Debug, Clone)]
pub struct Stored {
    pub id: i64,
    pub account_id: i64,
    pub txn: Txn,
    /// `None` is Uncategorized.
    pub category: Option<String>,
    /// The user changed the category or the tags by hand. Rules do not touch the row.
    pub edited: bool,
    /// Sorted.
    pub tags: Vec<String>,
}

fn clean_tags(tags: &[String]) -> Res<Vec<String>> {
    let mut clean = Vec::new();
    for t in tags {
        let n = tags::normalize(t).ok_or_else(|| {
            format!(
                "\"{}\" is not a tag. A tag is 1 to {} characters.",
                t.trim(),
                tags::MAX_LEN
            )
        })?;
        if !clean.contains(&n) {
            clean.push(n);
        }
    }
    clean.sort();
    Ok(clean)
}

fn clean_regexes(regexes: &[String]) -> Res<Vec<String>> {
    let list: Vec<String> = regexes
        .iter()
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty())
        .collect();
    if list.is_empty() {
        return Err("A pattern needs at least one regex.".into());
    }
    for r in &list {
        patterns::validate(r).map_err(|e| format!("Bad regex \"{r}\": {e}"))?;
    }
    let mut seen = Vec::new();
    for r in list {
        if !seen.contains(&r) {
            seen.push(r);
        }
    }
    Ok(seen)
}

/// The ids in a JSON array of numbers, like "[3,7]".
fn ids(json: &str) -> Vec<i64> {
    json.trim_matches(['[', ']'])
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect()
}

/// The JSON array of the ids, each once.
fn id_array(patterns: &[i64]) -> String {
    let mut seen: Vec<String> = Vec::new();
    for p in patterns {
        if !seen.contains(&p.to_string()) {
            seen.push(p.to_string());
        }
    }
    format!("[{}]", seen.join(","))
}

/// The flow with trimmed names, clean tags and conditions that can be read.
fn clean_steps(steps: &[Step]) -> Res<Vec<Step>> {
    steps
        .iter()
        .map(|s| {
            Ok(match s {
                Step::Add { category, tags } => Step::Add {
                    category: category.trim().to_string(),
                    tags: clean_tags(tags)?,
                },
                Step::If {
                    patterns,
                    when,
                    yes,
                    no,
                } => {
                    let when = when.trim().to_string();
                    if when.is_empty() && patterns.is_empty() {
                        return Err("An If box needs a pattern or a condition.".into());
                    }
                    crate::filter::RuleFilter::parse(&when)?;
                    Step::If {
                        patterns: patterns.clone(),
                        when,
                        yes: clean_steps(yes)?,
                        no: clean_steps(no)?,
                    }
                }
            })
        })
        .collect()
}

impl Store {
    /// Run `f` as one step: all of it, or none. It can run inside another step.
    pub fn atomic<T>(&self, f: impl FnOnce() -> Res<T>) -> Res<T> {
        self.0.execute_batch("SAVEPOINT atomic_step").map_err(db)?;
        match f() {
            Ok(v) => {
                self.0.execute_batch("RELEASE atomic_step").map_err(db)?;
                Ok(v)
            }
            Err(e) => {
                let _ = self
                    .0
                    .execute_batch("ROLLBACK TO atomic_step; RELEASE atomic_step");
                Err(e)
            }
        }
    }

    // ---- Patterns ----

    /// Every pattern: the user's first, then the built-in ones, each part oldest first. This is
    /// the order in which they match.
    pub fn patterns(&self) -> DbResult<Vec<Pattern>> {
        let mut regexes: HashMap<i64, Vec<String>> = HashMap::new();
        let mut q = self
            .0
            .prepare("SELECT group_id, regex FROM patterns ORDER BY id")?;
        for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (g, re) = r?;
            regexes.entry(g).or_default().push(re);
        }
        let mut q = self
            .0
            .prepare("SELECT id, label, builtin FROM pattern_groups ORDER BY builtin, id")?;
        q.query_map([], |r| {
            let id: i64 = r.get(0)?;
            Ok(Pattern {
                id,
                label: r.get(1)?,
                regexes: regexes.get(&id).cloned().unwrap_or_default(),
                builtin: r.get::<_, i64>(2)? != 0,
            })
        })?
        .collect()
    }

    pub fn find_pattern(&self, label: &str) -> DbResult<Option<i64>> {
        match self.0.query_row(
            "SELECT id FROM pattern_groups WHERE label = ?1",
            [label.trim()],
            |r| r.get(0),
        ) {
            Ok(id) => Ok(Some(id)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn check_label(&self, label: &str, except: i64) -> Res<String> {
        let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
        if label.is_empty() {
            return Err("A pattern needs a label.".into());
        }
        if let Some(id) = self.find_pattern(&label).map_err(db)?
            && id != except
        {
            return Err(format!(
                "The pattern \"{label}\" exists already. Add the regex to it instead."
            ));
        }
        Ok(label)
    }

    /// A new pattern of the user's. The regexes are checked first, and the label must be new.
    pub fn add_pattern(&self, label: &str, regexes: &[String]) -> Res<i64> {
        let regexes = clean_regexes(regexes)?;
        let label = self.check_label(label, 0)?;
        self.atomic(|| {
            self.say(format!(
                "Creating pattern \"{label}\" with {} regexes",
                regexes.len()
            ));
            self.0
                .execute("INSERT INTO pattern_groups (label) VALUES (?1)", [&label])
                .map_err(db)?;
            let id = self.0.last_insert_rowid();
            for r in &regexes {
                self.0
                    .execute(
                        "INSERT INTO patterns (group_id, regex) VALUES (?1, ?2)",
                        params![id, r],
                    )
                    .map_err(db)?;
            }
            Ok(id)
        })
    }

    /// Replace the label and the regexes. A built-in pattern that is changed becomes the user's.
    pub fn update_pattern(&self, id: i64, label: &str, regexes: &[String]) -> Res<()> {
        let regexes = clean_regexes(regexes)?;
        let label = self.check_label(label, id)?;
        self.atomic(|| {
            self.say(format!(
                "Saving pattern \"{label}\" with {} regexes",
                regexes.len()
            ));
            self.0
                .execute(
                    "UPDATE pattern_groups SET label = ?2, builtin = 0 WHERE id = ?1",
                    params![id, label],
                )
                .map_err(db)?;
            self.0
                .execute("DELETE FROM patterns WHERE group_id = ?1", [id])
                .map_err(db)?;
            for r in &regexes {
                self.0
                    .execute(
                        "INSERT INTO patterns (group_id, regex) VALUES (?1, ?2)",
                        params![id, r],
                    )
                    .map_err(db)?;
            }
            self.apply_rules(false).map(|_| ())
        })
    }

    /// Add one regex to a pattern, then run the rules.
    pub fn add_regex(&self, id: i64, regex: &str) -> Res<()> {
        self.add_regexes(id, std::slice::from_ref(&regex.to_string()))
    }

    /// Add the regexes a pattern does not have yet, then run the rules once.
    pub fn add_regexes(&self, id: i64, regexes: &[String]) -> Res<()> {
        let regexes = clean_regexes(regexes)?;
        self.atomic(|| {
            let label = self.label_of(id);
            let mut added = 0;
            for regex in &regexes {
                let have: i64 = self
                    .0
                    .query_row(
                        "SELECT COUNT(*) FROM patterns WHERE group_id = ?1 AND regex = ?2",
                        params![id, regex],
                        |r| r.get(0),
                    )
                    .map_err(db)?;
                if have > 0 {
                    self.say(format!("\"{label}\" has {regex} already"));
                    continue;
                }
                self.say(format!("Adding {regex} to \"{label}\""));
                self.0
                    .execute(
                        "INSERT INTO patterns (group_id, regex) VALUES (?1, ?2)",
                        params![id, regex],
                    )
                    .map_err(db)?;
                added += 1;
            }
            if added > 0 {
                self.0
                    .execute("UPDATE pattern_groups SET builtin = 0 WHERE id = ?1", [id])
                    .map_err(db)?;
            }
            self.apply_rules(false).map(|_| ())
        })
    }

    /// The label of a pattern, for a message.
    fn label_of(&self, id: i64) -> String {
        self.0
            .query_row(
                "SELECT label FROM pattern_groups WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap_or_default()
    }

    /// The pattern goes, and the rules that take no other pattern. Returns how many rules went.
    pub fn delete_pattern(&self, id: i64) -> Res<usize> {
        self.atomic(|| {
            self.say(format!(
                "Removing pattern \"{}\" and updating its rules",
                self.label_of(id)
            ));
            let count = || {
                self.0
                    .query_row("SELECT COUNT(*) FROM rules", [], |r| r.get::<_, i64>(0))
                    .map_err(db)
            };
            let before = count()?;
            // The id leaves every list, because SQLite can give it to a new pattern. A rule
            // with no pattern left goes too.
            for mut r in self.rules().map_err(db)? {
                let rest: Vec<i64> = r.patterns.iter().copied().filter(|p| *p != id).collect();
                let mut steps = rules::map_patterns(&r.steps, &|p| (*p != id).then_some(*p));
                rules::prune(&mut steps);
                // A rule that loses its last pattern would widen to every row, so it goes too.
                if (rest.is_empty() && !r.patterns.is_empty()) || steps.is_empty() {
                    self.0
                        .execute("DELETE FROM rules WHERE id = ?1", [r.id])
                        .map_err(db)?;
                    continue;
                }
                if rest != r.patterns {
                    self.write_rule_patterns(r.id, &rest)?;
                }
                if steps != r.steps {
                    r.steps = steps;
                    self.write_rule_steps(r.id, &r.steps)?;
                }
            }
            self.0
                .execute("DELETE FROM pattern_groups WHERE id = ?1", [id])
                .map_err(db)?;
            let gone = before - count()?;
            self.apply_rules(false)?;
            Ok(gone as usize)
        })
    }

    /// Put several patterns together under `label`, which is one of their labels or a new one.
    /// The regexes join, and every rule that took one of them takes the combined pattern.
    /// Returns its id.
    pub fn combine_patterns(&self, ids: &[i64], label: &str) -> Res<i64> {
        let parts: Vec<Pattern> = self
            .patterns()
            .map_err(db)?
            .into_iter()
            .filter(|p| ids.contains(&p.id))
            .collect();
        if parts.len() < 2 {
            return Err("Pick two or more patterns to combine.".into());
        }
        let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
        self.say(format!("Joining {} patterns into \"{label}\"", parts.len()));
        // Keep the pattern that already has the name.
        let keep = parts
            .iter()
            .find(|p| p.label.eq_ignore_ascii_case(&label))
            .unwrap_or(&parts[0])
            .id;
        let regexes: Vec<String> = parts.iter().flat_map(|p| p.regexes.clone()).collect();
        self.atomic(|| {
            let mut seen: Vec<Rule> = Vec::new();
            let to_keep = |p: &i64| Some(if ids.contains(p) { keep } else { *p });
            for r in self.rules().map_err(db)? {
                let takes = r.patterns.iter().any(|p| ids.contains(p));
                let steps = rules::map_patterns(&r.steps, &to_keep);
                if !takes {
                    if steps != r.steps {
                        self.write_rule_steps(r.id, &steps)?;
                    }
                    continue;
                }
                let mut to = vec![keep];
                to.extend(r.patterns.iter().filter(|p| !ids.contains(p)));
                // Two rules that now say the same thing become one.
                let same = seen
                    .iter()
                    .any(|x| (&x.patterns, &x.steps) == (&to, &steps));
                if same {
                    self.0
                        .execute("DELETE FROM rules WHERE id = ?1", [r.id])
                        .map_err(db)?;
                    continue;
                }
                self.write_rule_patterns(r.id, &to)?;
                self.write_rule_steps(r.id, &steps)?;
                seen.push(Rule {
                    patterns: to,
                    steps,
                    ..r
                });
            }
            for p in &parts {
                if p.id == keep {
                    continue;
                }
                self.0
                    .execute("DELETE FROM pattern_groups WHERE id = ?1", [p.id])
                    .map_err(db)?;
            }
            // Recurring hand picks go by merchant name.
            for p in &parts {
                self.0
                    .execute(
                        "UPDATE OR IGNORE recurring_assign SET merchant = ?2 WHERE merchant = ?1",
                        params![p.label, label],
                    )
                    .map_err(db)?;
                if p.label != label {
                    self.0
                        .execute(
                            "DELETE FROM recurring_assign WHERE merchant = ?1",
                            [&p.label],
                        )
                        .map_err(db)?;
                }
            }
            self.update_pattern(keep, &label, &regexes)?;
            Ok(keep)
        })
    }

    /// Add the built-in patterns and rules that are missing, and the built-in regexes that a
    /// pattern lacks. Returns how many things were added.
    pub fn restore_builtins(&self) -> Res<usize> {
        self.atomic(|| {
            self.say("Adding the built-in patterns and rules that are missing");
            let n = self.insert_builtins().map_err(db)?;
            self.apply_rules(false)?;
            Ok(n)
        })
    }

    pub(crate) fn insert_builtins(&self) -> DbResult<usize> {
        let mut added = 0;
        for (i, s) in patterns::seed().into_iter().enumerate() {
            let id = match self.find_pattern(&s.merchant)? {
                Some(id) => id,
                None => {
                    self.0.execute(
                        "INSERT INTO pattern_groups (label, builtin) VALUES (?1, 1)",
                        [&s.merchant],
                    )?;
                    added += 1;
                    self.0.last_insert_rowid()
                }
            };
            let have: i64 = self.0.query_row(
                "SELECT COUNT(*) FROM patterns WHERE group_id = ?1 AND regex = ?2",
                params![id, s.regex],
                |r| r.get(0),
            )?;
            if have == 0 {
                self.0.execute(
                    "INSERT INTO patterns (group_id, regex) VALUES (?1, ?2)",
                    params![id, s.regex],
                )?;
                added += 1;
            }
            let flow = Step::simple("", &s.category, &[]);
            let seeded: i64 = self.0.query_row(
                "SELECT COUNT(*) FROM rules WHERE seed = ?1",
                [&s.merchant],
                |r| r.get(0),
            )?;
            let same = self
                .rules()?
                .iter()
                .any(|r| r.patterns == [id] && r.steps == flow);
            if seeded == 0 && !same {
                self.0.execute(
                    "INSERT INTO rules (pos, patterns, steps, builtin, seed) VALUES (?1, json_array(?2), ?3, 1, ?4)",
                    params![i as i64, id, rules::to_text(&flow), s.merchant],
                )?;
                self.keep_category(&s.category)?;
                added += 1;
            }
        }
        Ok(added)
    }

    // ---- Rules ----

    /// Every rule in the order it runs: the user's first, then the built-in ones.
    pub fn rules(&self) -> DbResult<Vec<Rule>> {
        let mut q = self
            .0
            .prepare("SELECT id, patterns, steps, builtin, off, changed, name FROM rules ORDER BY builtin, pos, id")?;
        q.query_map([], |r| {
            Ok(Rule {
                id: r.get(0)?,
                patterns: ids(&r.get::<_, String>(1)?),
                steps: rules::from_text(&r.get::<_, String>(2)?)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?,
                builtin: r.get::<_, i64>(3)? != 0,
                off: r.get::<_, i64>(4)? != 0,
                changed: r.get::<_, i64>(5)? != 0,
                name: r.get(6)?,
            })
        })?
        .collect()
    }

    /// Check a rule before it is stored. Returns the flow with clean tags and no empty box.
    fn check_rule(&self, patterns: &[i64], steps: &[Step]) -> Res<Vec<Step>> {
        for p in patterns.iter().chain(&rules::gives(steps).patterns) {
            let n: i64 = self
                .0
                .query_row(
                    "SELECT COUNT(*) FROM pattern_groups WHERE id = ?1",
                    [p],
                    |r| r.get(0),
                )
                .map_err(db)?;
            if n == 0 {
                return Err("A rule needs a pattern.".into());
            }
        }
        let mut steps = clean_steps(steps)?;
        rules::prune(&mut steps);
        if steps.is_empty() {
            return Err("A rule needs a category or at least one tag.".into());
        }
        if !rules::narrowed(patterns, &steps) {
            return Err("A rule needs a pattern or a param.".into());
        }
        Ok(steps)
    }

    fn write_rule_patterns(&self, id: i64, patterns: &[i64]) -> Res<()> {
        self.0
            .execute(
                "UPDATE rules SET patterns = ?2 WHERE id = ?1",
                params![id, id_array(patterns)],
            )
            .map_err(db)?;
        Ok(())
    }

    /// Store the flow of a rule, and make the categories and tags it gives.
    fn write_rule_steps(&self, id: i64, steps: &[Step]) -> Res<()> {
        self.0
            .execute(
                "UPDATE rules SET steps = ?2 WHERE id = ?1",
                params![id, rules::to_text(steps)],
            )
            .map_err(db)?;
        let gives = rules::gives(steps);
        for c in &gives.categories {
            self.keep_category(c).map_err(db)?;
        }
        for t in &gives.tags {
            self.ensure_color(t).map_err(db)?;
        }
        Ok(())
    }

    /// Change the boxes of every rule. A rule left with nothing to give is deleted.
    fn rewrite_rules(&self, f: &mut impl FnMut(&mut String, &mut Vec<String>)) -> Res<()> {
        for mut r in self.rules().map_err(db)? {
            let before = r.steps.clone();
            rules::edit_adds(&mut r.steps, f);
            if r.steps.is_empty() {
                self.0
                    .execute("DELETE FROM rules WHERE id = ?1", [r.id])
                    .map_err(db)?;
            } else if r.steps != before {
                self.write_rule_steps(r.id, &r.steps)?;
            }
        }
        Ok(())
    }

    /// A new rule of the user's, last in the user's list. Rows the user did not edit are
    /// sorted again at once.
    pub fn add_rule(&self, patterns: &[i64], steps: &[Step]) -> Res<i64> {
        let steps = self.check_rule(patterns, steps)?;
        self.atomic(|| {
            self.say("Writing the new flow");
            let pos: i64 = self
                .0
                .query_row(
                    "SELECT COALESCE(MAX(pos), -1) + 1 FROM rules WHERE builtin = 0",
                    [],
                    |r| r.get(0),
                )
                .map_err(db)?;
            self.0
                .execute(
                    "INSERT INTO rules (pos, patterns, steps) VALUES (?1, ?2, '')",
                    params![pos, id_array(patterns)],
                )
                .map_err(db)?;
            let id = self.0.last_insert_rowid();
            self.write_rule_steps(id, &steps)?;
            self.apply_rules(false)?;
            Ok(id)
        })
    }

    /// Change a rule. A system flow stays one, and is marked as changed.
    pub fn update_rule(&self, id: i64, patterns: &[i64], steps: &[Step]) -> Res<()> {
        let steps = self.check_rule(patterns, steps)?;
        self.atomic(|| {
            self.say("Writing the changed flow");
            self.0
                .execute("UPDATE rules SET changed = builtin WHERE id = ?1", [id])
                .map_err(db)?;
            self.write_rule_patterns(id, patterns)?;
            self.write_rule_steps(id, &steps)?;
            self.apply_rules(false).map(|_| ())
        })
    }

    /// Name a flow. '' takes the name away.
    pub fn set_rule_name(&self, id: i64, name: &str) -> Res<()> {
        self.0
            .execute(
                "UPDATE rules SET name = ?2 WHERE id = ?1",
                params![id, name.trim()],
            )
            .map(|_| ())
            .map_err(db)
    }

    /// Disable a flow, or enable it again.
    pub fn set_rule_off(&self, id: i64, off: bool) -> Res<()> {
        self.atomic(|| {
            self.say(if off {
                "Turning the flow off"
            } else {
                "Turning the flow on"
            });
            self.0
                .execute("UPDATE rules SET off = ?2 WHERE id = ?1", params![id, off])
                .map_err(db)?;
            self.apply_rules(false).map(|_| ())
        })
    }

    /// Put a system flow back as it came with the app. Its pattern is made again if it is gone.
    pub fn restore_rule(&self, id: i64) -> Res<()> {
        let merchant: Option<String> = self
            .0
            .query_row("SELECT seed FROM rules WHERE id = ?1", [id], |r| r.get(0))
            .map_err(db)?;
        let seed = patterns::seed()
            .into_iter()
            .find(|s| merchant.as_deref() == Some(s.merchant.as_str()))
            .ok_or("This flow did not come with the app.")?;
        self.atomic(|| {
            self.say(format!(
                "Restoring the system flow for \"{}\"",
                seed.merchant
            ));
            let pattern = match self.find_pattern(&seed.merchant).map_err(db)? {
                Some(p) => p,
                None => {
                    let p = self.add_pattern(&seed.merchant, std::slice::from_ref(&seed.regex))?;
                    self.0
                        .execute("UPDATE pattern_groups SET builtin = 1 WHERE id = ?1", [p])
                        .map_err(db)?;
                    p
                }
            };
            self.write_rule_patterns(id, &[pattern])?;
            self.write_rule_steps(id, &Step::simple("", &seed.category, &[]))?;
            self.0
                .execute(
                    "UPDATE rules SET changed = 0, name = '' WHERE id = ?1",
                    [id],
                )
                .map_err(db)?;
            self.apply_rules(false).map(|_| ())
        })
    }

    pub fn delete_rule(&self, id: i64) -> Res<()> {
        self.atomic(|| {
            self.say("Removing the flow");
            self.0
                .execute("DELETE FROM rules WHERE id = ?1", [id])
                .map_err(db)?;
            self.apply_rules(false).map(|_| ())
        })
    }

    /// Swap a rule with its neighbor in the list. A rule does not cross from the user's rules
    /// to the built-in ones.
    pub fn move_rule(&self, id: i64, up: bool) -> Res<()> {
        let rules = self.rules().map_err(db)?;
        let Some(i) = rules.iter().position(|r| r.id == id) else {
            return Ok(());
        };
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        let Some(j) = j.filter(|j| *j < rules.len() && rules[*j].builtin == rules[i].builtin)
        else {
            return Ok(());
        };
        // Give every rule of the class its list position, then swap the two.
        self.atomic(|| {
            self.say("Changing the run order");
            let class: Vec<i64> = rules
                .iter()
                .filter(|r| r.builtin == rules[i].builtin)
                .map(|r| r.id)
                .collect();
            let (a, b) = (
                class.iter().position(|x| *x == rules[i].id).unwrap(),
                class.iter().position(|x| *x == rules[j].id).unwrap(),
            );
            let mut order = class;
            order.swap(a, b);
            for (pos, rid) in order.iter().enumerate() {
                self.0
                    .execute(
                        "UPDATE rules SET pos = ?2 WHERE id = ?1",
                        params![rid, pos as i64],
                    )
                    .map_err(db)?;
            }
            self.apply_rules(false).map(|_| ())
        })
    }

    /// The rules that add `tag`, by rule id.
    pub fn rules_of_tag(&self, tag: &str) -> DbResult<Vec<i64>> {
        Ok(self
            .rules()?
            .into_iter()
            .filter(|r| rules::gives(&r.steps).tags.iter().any(|t| t == tag))
            .map(|r| r.id)
            .collect())
    }

    /// The tag is added by exactly these rules. A rule new to the tag gets it in a box at the
    /// end of its flow. A rule that loses it keeps its other results.
    pub fn set_tag_rules(&self, tag: &str, ids: &[i64]) -> Res<()> {
        let tag = tags::normalize(tag)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        self.atomic(|| {
            self.say(format!("Setting the rules that add the tag \"{tag}\""));
            for mut r in self.rules().map_err(db)? {
                let has = rules::gives(&r.steps).tags.contains(&tag);
                let want = ids.contains(&r.id);
                if want && !has {
                    r.steps.push(Step::Add {
                        category: String::new(),
                        tags: vec![tag.clone()],
                    });
                } else if has && !want {
                    rules::edit_adds(&mut r.steps, &mut |_, tags| tags.retain(|t| *t != tag));
                } else {
                    continue;
                }
                if r.steps.is_empty() {
                    self.0
                        .execute("DELETE FROM rules WHERE id = ?1", [r.id])
                        .map_err(db)?;
                } else {
                    self.write_rule_steps(r.id, &r.steps)?;
                }
            }
            self.ensure_color(&tag).map_err(db)?;
            self.apply_rules(false).map(|_| ())
        })
    }

    // ---- Categories ----

    /// The category row for a name, made when missing. An empty name is no category.
    pub(crate) fn keep_category(&self, name: &str) -> DbResult<()> {
        if !name.is_empty() {
            self.0.execute(
                "INSERT OR IGNORE INTO categories (name) VALUES (?1)",
                [name],
            )?;
        }
        Ok(())
    }

    /// Every category with the number of rules that give it, by name.
    pub fn categories(&self) -> DbResult<Vec<(String, usize)>> {
        let given: Vec<Vec<String>> = self
            .rules()?
            .iter()
            .map(|r| rules::gives(&r.steps).categories)
            .collect();
        let mut q = self
            .0
            .prepare("SELECT name FROM categories ORDER BY name COLLATE NOCASE")?;
        q.query_map([], |r| {
            let name: String = r.get(0)?;
            let n = given.iter().filter(|c| c.contains(&name)).count();
            Ok((name, n))
        })?
        .collect()
    }

    pub fn add_category(&self, name: &str) -> Res<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A category needs a name.".into());
        }
        self.say(format!("Adding category \"{name}\""));
        let n: i64 = self
            .0
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE name = ?1",
                [name],
                |r| r.get(0),
            )
            .map_err(db)?;
        if n > 0 {
            return Err(format!("The category \"{name}\" exists already."));
        }
        self.keep_category(name).map_err(db)
    }

    /// Its rules and rows move with the name. The new name must be free.
    pub fn rename_category(&self, old: &str, new: &str) -> Res<()> {
        let new = new.trim();
        if new.is_empty() {
            return Err("A category needs a name.".into());
        }
        if new == old {
            return Ok(());
        }
        self.say(format!(
            "Renaming category \"{old}\" to \"{new}\" in rules and rows"
        ));
        let taken: i64 = self
            .0
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE name = ?1",
                [new],
                |r| r.get(0),
            )
            .map_err(db)?;
        if taken > 0 {
            return Err(format!("The category \"{new}\" exists already."));
        }
        self.atomic(|| {
            for sql in [
                "UPDATE categories SET name = ?2 WHERE name = ?1",
                "UPDATE txns SET category = ?2 WHERE category = ?1",
            ] {
                self.0.execute(sql, params![old, new]).map_err(db)?;
            }
            self.rewrite_rules(&mut |category, _| {
                if category == old {
                    *category = new.to_string();
                }
            })
        })
    }

    /// The category goes. Rows that had it become Uncategorized (the rules then sort the rows
    /// the user did not edit). A rule that gave only this category goes too. Returns the number
    /// of rules that gave it.
    pub fn delete_category(&self, name: &str) -> Res<usize> {
        self.atomic(|| {
            self.say(format!("Removing category \"{name}\" from rules and rows"));
            let n = self
                .categories()
                .map_err(db)?
                .into_iter()
                .find(|c| c.0 == name)
                .map_or(0, |c| c.1);
            self.rewrite_rules(&mut |category, _| {
                if category == name {
                    category.clear();
                }
            })?;
            self.0
                .execute(
                    "UPDATE txns SET category = NULL WHERE category = ?1",
                    [name],
                )
                .map_err(db)?;
            self.0
                .execute("DELETE FROM categories WHERE name = ?1", [name])
                .map_err(db)?;
            self.apply_rules(false)?;
            Ok(n)
        })
    }

    // ---- Rows ----

    /// Every row of every account, by account and date, with its category and tags.
    pub fn stored_rows(&self) -> DbResult<Vec<Stored>> {
        let mut tags: HashMap<i64, Vec<String>> = HashMap::new();
        let mut q = self
            .0
            .prepare("SELECT txn_id, tag FROM txn_tags ORDER BY tag")?;
        for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, t) = r?;
            tags.entry(id).or_default().push(t);
        }
        let mut q = self.0.prepare(
            "SELECT id, account_id, date, narration, reference, amount, balance, category, edited
             FROM txns ORDER BY account_id, date, id",
        )?;
        q.query_map([], |r| {
            let date: String = r.get(2)?;
            let id: i64 = r.get(0)?;
            Ok(Stored {
                id,
                account_id: r.get(1)?,
                txn: Txn {
                    date: NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    narration: r.get(3)?,
                    reference: r.get(4)?,
                    amount: r.get(5)?,
                    balance: r.get(6)?,
                },
                category: r.get(7)?,
                edited: r.get::<_, i64>(8)? != 0,
                tags: tags.remove(&id).unwrap_or_default(),
            })
        })?
        .collect()
    }

    /// The sorter for the patterns and rules as stored now.
    pub fn sorter(&self) -> Res<Sorter> {
        Sorter::new(&self.patterns().map_err(db)?, &self.rules().map_err(db)?)
    }

    /// Run the rules on the rows that were not edited by hand. With `all`, also run the user's
    /// own rules on the edited rows. Returns the number of rows that changed.
    pub fn apply_rules(&self, all: bool) -> Res<usize> {
        self.run_rules(&|_| all)
    }

    /// Run every rule on each row the user never edited. On an edited row that `wanted` names,
    /// run only the user's rules: a system rule never changes what the user set.
    fn run_rules(&self, wanted: &dyn Fn(&Stored) -> bool) -> Res<usize> {
        self.say("Reading the patterns and rules");
        let sorter = self.sorter()?;
        let mut own = self.rules().map_err(db)?;
        own.retain(|r| !r.builtin);
        let mine = Sorter::new(&self.patterns().map_err(db)?, &own)?;
        self.say("Reading the rows");
        let rows = self.stored_rows().map_err(db)?;
        self.atomic(|| {
            let mut changed = 0;
            let todo: Vec<_> = rows.iter().filter(|r| !r.edited || wanted(r)).collect();
            self.say(format!("Checking {} rows against the rules", todo.len()));
            for (i, r) in todo.iter().enumerate() {
                self.step(i + 1, todo.len());
                let (category, tags) = if r.edited {
                    // A user rule sets its category and adds its tags. The rest stays.
                    let s = mine.sort(&r.txn);
                    let mut tags = r.tags.clone();
                    tags.extend(s.tags);
                    tags.sort();
                    tags.dedup();
                    (s.category.or_else(|| r.category.clone()), tags)
                } else {
                    let s = sorter.sort(&r.txn);
                    (s.category, s.tags)
                };
                let mut had = r.tags.clone();
                had.sort();
                if category == r.category && tags == had {
                    continue;
                }
                self.0
                    .execute(
                        "UPDATE txns SET category = ?2 WHERE id = ?1",
                        params![r.id, category],
                    )
                    .map_err(db)?;
                if tags != had {
                    self.0
                        .execute("DELETE FROM txn_tags WHERE txn_id = ?1", [r.id])
                        .map_err(db)?;
                    for t in &tags {
                        self.0
                            .execute(
                                "INSERT INTO txn_tags (txn_id, tag) VALUES (?1, ?2)",
                                params![r.id, t],
                            )
                            .map_err(db)?;
                    }
                }
                changed += 1;
            }
            self.say(format!("{changed} rows got a new category or tags"));
            let edited = todo.iter().filter(|r| r.edited).count();
            if edited > 0 {
                self.say(format!("Ran only your rules on {edited} rows you edited"));
            }
            if rows.len() > todo.len() {
                let kept = rows.len() - todo.len();
                self.say(format!("Left {kept} rows you edited by hand as they are"));
            }
            Ok(changed)
        })
    }

    /// Apply a batch of row edits in one step: all of them, or none. Each edit marks its row as
    /// edited by hand, except `Reset`, which runs the rules on the row: all of them on a row never edited, only the
    /// user's on an edited one.
    pub fn apply_edits(&self, edits: &[Edit]) -> Res<()> {
        self.atomic(|| {
            let mut rows: Vec<i64> = edits
                .iter()
                .map(|e| match e {
                    Edit::Category(id, _)
                    | Edit::AddTag(id, _)
                    | Edit::RemoveTag(id, _)
                    | Edit::Reset(id) => *id,
                })
                .collect();
            rows.sort_unstable();
            rows.dedup();
            self.say(format!("Changing {} rows", rows.len()));
            let mut reset = Vec::new();
            for (i, e) in edits.iter().enumerate() {
                self.step(i + 1, edits.len());
                match e {
                    Edit::Category(id, c) => self.set_txn_category(*id, c.as_deref())?,
                    Edit::AddTag(id, g) => self.add_tag(*id, g)?,
                    Edit::RemoveTag(id, g) => self.remove_tag(*id, g).map_err(db)?,
                    Edit::Reset(id) => reset.push(*id),
                }
            }
            if !reset.is_empty() {
                self.run_rules(&|r| reset.contains(&r.id))?;
            }
            Ok(())
        })
    }

    fn mark_edited(&self, txn_id: i64) -> DbResult<()> {
        self.0
            .execute("UPDATE txns SET edited = 1 WHERE id = ?1", [txn_id])?;
        Ok(())
    }

    /// Set the category of one row by hand (`None` is Uncategorized) and make the category if
    /// it is new. The row is then left alone by rules.
    pub fn set_txn_category(&self, txn_id: i64, category: Option<&str>) -> Res<()> {
        let c = category.map(str::trim).filter(|c| !c.is_empty());
        if let Some(c) = c {
            self.keep_category(c).map_err(db)?;
        }
        self.0
            .execute(
                "UPDATE txns SET category = ?2, edited = 1 WHERE id = ?1",
                params![txn_id, c],
            )
            .map_err(db)?;
        Ok(())
    }

    /// Add a tag to a row by hand. The tag is cleaned first. A tag the row has already is not
    /// added twice. The row is then left alone by rules.
    pub fn add_tag(&self, txn_id: i64, tag: &str) -> Res<()> {
        let tag = tags::normalize(tag)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        self.0
            .execute(
                "INSERT INTO txn_tags (txn_id, tag) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                params![txn_id, tag],
            )
            .map_err(db)?;
        self.mark_edited(txn_id).map_err(db)?;
        self.ensure_color(&tag).map_err(db)
    }

    pub fn remove_tag(&self, txn_id: i64, tag: &str) -> DbResult<()> {
        self.0.execute(
            "DELETE FROM txn_tags WHERE txn_id = ?1 AND tag = ?2",
            params![txn_id, tag],
        )?;
        self.mark_edited(txn_id)
    }

    // ---- Tags and their colors ----

    /// A tag with no color gets the next unused preset, so a new tag is never plain.
    /// The user can change it.
    fn ensure_color(&self, tag: &str) -> DbResult<()> {
        let colors = self.tag_colors()?;
        if !colors.contains_key(tag) {
            let used: Vec<String> = colors.into_values().collect();
            self.0.execute(
                "INSERT INTO tag_colors (tag, color) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                params![tag, tags::suggest_color(&used)],
            )?;
        }
        Ok(())
    }

    /// Make a tag. It needs no rule and no row. `color` is "#RRGGBB"; none picks the next preset.
    pub fn create_tag(&self, tag: &str, color: Option<&str>) -> Res<String> {
        let tag = tags::normalize(tag)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        self.say(format!("Adding tag \"{tag}\""));
        match color {
            Some(c) => self.set_tag_color(&tag, c)?,
            None => self.ensure_color(&tag).map_err(db)?,
        }
        Ok(tag)
    }

    /// Rename a tag everywhere. If the new name is already a tag the two merge.
    pub fn rename_tag(&self, old: &str, new: &str) -> Res<()> {
        let new = tags::normalize(new)
            .ok_or_else(|| format!("A tag is 1 to {} characters.", tags::MAX_LEN))?;
        if new == old {
            return Ok(());
        }
        self.atomic(|| {
            self.say(format!(
                "Renaming tag \"{old}\" to \"{new}\" in rules and rows"
            ));
            for table in ["txn_tags", "tag_colors"] {
                self.0
                    .execute(
                        &format!("UPDATE OR IGNORE {table} SET tag = ?2 WHERE tag = ?1"),
                        params![old, new],
                    )
                    .map_err(db)?;
                self.0
                    .execute(&format!("DELETE FROM {table} WHERE tag = ?1"), [old])
                    .map_err(db)?;
            }
            self.rewrite_rules(&mut |_, tags| {
                for t in tags.iter_mut().filter(|t| *t == old) {
                    t.clone_from(&new);
                }
                tags.sort();
                tags.dedup();
            })?;
            self.ensure_color(&new).map_err(db)
        })
    }

    /// The tag leaves every row, every rule and the color list.
    pub fn delete_tag(&self, tag: &str) -> Res<()> {
        self.atomic(|| {
            self.say(format!("Removing tag \"{tag}\" from rules and rows"));
            self.rewrite_rules(&mut |_, tags| tags.retain(|t| t != tag))?;
            for table in ["txn_tags", "tag_colors"] {
                self.0
                    .execute(&format!("DELETE FROM {table} WHERE tag = ?1"), [tag])
                    .map_err(db)?;
            }
            self.apply_rules(false).map(|_| ())
        })
    }

    /// Color of each tag that has one, as "#RRGGBB".
    pub fn tag_colors(&self) -> DbResult<HashMap<String, String>> {
        let mut q = self.0.prepare("SELECT tag, color FROM tag_colors")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Give a tag a color. The color replaces an earlier one.
    pub fn set_tag_color(&self, tag: &str, color: &str) -> Res<()> {
        let tag = tags::normalize(tag).ok_or("That is not a tag.")?;
        let color = tags::hex(tags::parse_color(color).ok_or("A color looks like #F4623A.")?);
        self.0
            .execute(
                "INSERT INTO tag_colors (tag, color) VALUES (?1, ?2) ON CONFLICT (tag) DO UPDATE SET color = ?2",
                params![tag, color],
            )
            .map(|_| ())
            .map_err(db)
    }

    pub fn clear_tag_color(&self, tag: &str) -> DbResult<()> {
        self.0
            .execute("DELETE FROM tag_colors WHERE tag = ?1", [tag])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Progress;
    use crate::{Statement, bank::Bank};

    /// Three rows: a Swiggy debit of 900, a Swiggy debit of 90, and a shop debit.
    fn store() -> Store {
        let mut s = Store::in_memory().unwrap();
        let t = |day, amount, balance, n: &str| Txn {
            date: NaiveDate::from_ymd_opt(2026, 1, day).unwrap(),
            narration: n.into(),
            reference: String::new(),
            amount,
            balance,
        };
        let st = Statement {
            customer_id: "C".into(),
            account_no: "1".into(),
            opening: 100_000,
            closing: 100_000 - 90_000 - 9_000 - 5_000,
            txns: vec![
                t(1, -90_000, 10_000, "UPI-SWIGGY-A"),
                t(2, -9_000, 1_000, "UPI-SWIGGY-B"),
                t(3, -5_000, -4_000, "UPI-MYSHOP-C"),
            ],
        };
        s.import(Bank::Axis, &st, "x").unwrap();
        s
    }

    fn cats(s: &Store) -> Vec<Option<String>> {
        s.stored_rows()
            .unwrap()
            .into_iter()
            .map(|r| r.category)
            .collect()
    }

    #[test]
    fn a_new_store_has_built_in_patterns_and_rules() {
        let s = store();
        let swiggy = s.find_pattern("swiggy").unwrap().unwrap();
        assert!(s.rules().unwrap().iter().any(|r| r.patterns == [swiggy]
            && rules::gives(&r.steps).categories == ["Food"]
            && r.builtin));
        assert_eq!(cats(&s), [Some("Food".into()), Some("Food".into()), None]);
    }

    #[test]
    fn patterns_need_a_unique_label_and_good_regexes() {
        let s = store();
        let id = s.add_pattern("My Shop", &["MYSHOP".into()]).unwrap();
        assert!(s.add_pattern("my  shop", &["X".into()]).is_err());
        assert!(s.add_pattern("Other", &["(".into()]).is_err());
        assert!(s.add_pattern("Other", &[]).is_err());
        assert!(s.add_pattern(" ", &["X".into()]).is_err());
        s.add_regex(id, "SHOPTWO").unwrap();
        s.add_regex(id, "SHOPTWO").unwrap();
        let p = s
            .patterns()
            .unwrap()
            .into_iter()
            .find(|p| p.id == id)
            .unwrap();
        assert_eq!(p.regexes, ["MYSHOP", "SHOPTWO"]);
        // A pattern with no rule gives the merchant but no category.
        assert_eq!(cats(&s)[2], None);
    }

    #[test]
    fn a_rule_needs_a_pattern_and_something_to_give() {
        let s = store();
        let id = s.add_pattern("My Shop", &["MYSHOP".into()]).unwrap();
        assert!(s.add_rule(&[id], &Step::simple("", "", &[])).is_err());
        assert!(s.add_rule(&[9999], &Step::simple("", "Fun", &[])).is_err());
        assert!(
            s.add_rule(&[id], &Step::simple("-tag:x", "Fun", &[]))
                .is_err()
        );
        assert!(
            s.add_rule(&[id], &Step::simple("", "", &["  ".into()]))
                .is_err()
        );
        s.add_rule(
            &[id],
            &Step::simple("", "Fun", &["gift".into(), "gift".into()]),
        )
        .unwrap();
        assert_eq!(cats(&s)[2].as_deref(), Some("Fun"));
        assert_eq!(s.stored_rows().unwrap()[2].tags, ["gift"]);
        assert!(s.categories().unwrap().iter().any(|c| c.0 == "Fun"));
    }

    #[test]
    fn rule_filter_and_order_decide_the_category() {
        let s = store();
        let swiggy = s.find_pattern("Swiggy").unwrap().unwrap();
        let big = s
            .add_rule(
                &[swiggy],
                &Step::simple("-amt:>500", "Treats", &["big".into()]),
            )
            .unwrap();
        // The user's rule runs before the built-in one.
        assert_eq!(cats(&s)[..2], [Some("Treats".into()), Some("Food".into())]);
        s.delete_rule(big).unwrap();
        assert_eq!(cats(&s)[0].as_deref(), Some("Food"));
        assert!(s.stored_rows().unwrap()[0].tags.is_empty());
        // Move: two user rules swap, and the first one now wins.
        let a = s.add_rule(&[swiggy], &Step::simple("", "A", &[])).unwrap();
        let b = s.add_rule(&[swiggy], &Step::simple("", "B", &[])).unwrap();
        assert_eq!(cats(&s)[0].as_deref(), Some("A"));
        s.move_rule(b, true).unwrap();
        assert_eq!(cats(&s)[0].as_deref(), Some("B"));
        s.move_rule(b, true).unwrap(); // already first: nothing happens
        s.move_rule(a, false).unwrap(); // a is last of the user's rules: it does not pass the built-ins
        assert_eq!(cats(&s)[0].as_deref(), Some("B"));
    }

    #[test]
    fn hand_edits_are_kept_until_apply_to_all() {
        let s = store();
        let id = s.stored_rows().unwrap()[0].id;
        s.apply_edits(&[
            Edit::Category(id, Some("Gifts".into())),
            Edit::AddTag(id, "Q1".into()),
        ])
        .unwrap();
        let r = &s.stored_rows().unwrap()[0];
        assert!(r.edited);
        assert_eq!(
            (r.category.as_deref(), &r.tags[..]),
            (Some("Gifts"), &["Q1".to_string()][..])
        );
        // A new rule changes the other row, and leaves the edited one alone.
        let swiggy = s.find_pattern("Swiggy").unwrap().unwrap();
        s.add_rule(&[swiggy], &Step::simple("", "Meals", &["eat".into()]))
            .unwrap();
        let rows = s.stored_rows().unwrap();
        assert_eq!(rows[0].category.as_deref(), Some("Gifts"));
        assert_eq!(rows[1].category.as_deref(), Some("Meals"));
        assert_eq!(rows[1].tags, ["eat"]);
        // Apply to all runs the user's rule on the edited row too. The hand tag stays.
        assert_eq!(s.apply_rules(true).unwrap(), 1);
        let r = &s.stored_rows().unwrap()[0];
        assert!(r.edited);
        assert_eq!(r.category.as_deref(), Some("Meals"));
        assert_eq!(r.tags, ["Q1", "eat"]);
        // Reset on one row does the same.
        s.set_txn_category(id, None).unwrap();
        assert_eq!(cats(&s)[0], None);
        s.apply_edits(&[Edit::Reset(id)]).unwrap();
        assert_eq!(cats(&s)[0].as_deref(), Some("Meals"));
    }

    #[test]
    fn system_rules_leave_an_edited_row_alone() {
        let s = store();
        let id = s.stored_rows().unwrap()[0].id;
        // The first row is a Swiggy row, which a system rule puts in Food.
        s.set_txn_category(id, Some("Gifts")).unwrap();
        assert_eq!(s.apply_rules(true).unwrap(), 0);
        s.apply_edits(&[Edit::Reset(id)]).unwrap();
        let r = &s.stored_rows().unwrap()[0];
        assert_eq!((r.category.as_deref(), r.edited), (Some("Gifts"), true));
    }

    #[test]
    fn a_batch_of_edits_is_all_or_nothing() {
        let s = store();
        let id = s.stored_rows().unwrap()[0].id;
        assert!(
            s.apply_edits(&[
                Edit::Category(id, Some("Other".into())),
                Edit::AddTag(id, " ".into())
            ])
            .is_err()
        );
        let r = &s.stored_rows().unwrap()[0];
        assert!(!r.edited);
        assert_eq!(r.category.as_deref(), Some("Food"));
    }

    #[test]
    fn combined_patterns_keep_their_regexes_and_rules() {
        let s = store();
        let a = s.add_pattern("Cafe", &["CAFEX".into()]).unwrap();
        let b = s.add_pattern("Bar", &["BARX".into()]).unwrap();
        let c = s.add_pattern("Pub", &["PUBX".into()]).unwrap();
        s.add_rule(&[a], &Step::simple("", "Out", &[])).unwrap();
        s.add_rule(&[b], &Step::simple("", "Out", &[])).unwrap();
        s.add_rule(&[b, c], &Step::simple("", "", &["night".into()]))
            .unwrap();
        assert!(s.combine_patterns(&[a], "Cafe").is_err());
        assert_eq!(s.combine_patterns(&[a, b], "Drinks").unwrap(), a);
        let p = s.patterns().unwrap();
        let joined = p.iter().find(|p| p.id == a).unwrap();
        assert_eq!(joined.label, "Drinks");
        assert_eq!(joined.regexes, ["CAFEX", "BARX"]);
        assert!(p.iter().all(|p| p.id != b));
        let mine: Vec<Rule> = s
            .rules()
            .unwrap()
            .into_iter()
            .filter(|r| !r.builtin)
            .collect();
        // The two "Out" rules now say the same thing, so one is left.
        assert_eq!(mine.len(), 2);
        assert_eq!(mine[0].patterns, [a]);
        assert_eq!(mine[1].patterns, [a, c]);
        // A rule with another pattern stays when one of them is deleted.
        assert_eq!(s.delete_pattern(a).unwrap(), 1);
        let mine: Vec<Rule> = s
            .rules()
            .unwrap()
            .into_iter()
            .filter(|r| !r.builtin)
            .collect();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].patterns, [c]);
    }

    #[test]
    fn a_system_flow_can_be_disabled_edited_and_restored() {
        let s = store();
        let swiggy = s.find_pattern("Swiggy").unwrap().unwrap();
        let flow = s
            .rules()
            .unwrap()
            .into_iter()
            .find(|r| r.patterns == [swiggy])
            .unwrap();
        let food = |s: &Store| {
            cats(s)
                .iter()
                .filter(|c| c.as_deref() == Some("Food"))
                .count()
        };
        let before = food(&s);
        assert!(before > 0);
        s.set_rule_off(flow.id, true).unwrap();
        assert_eq!(food(&s), 0);
        s.set_rule_off(flow.id, false).unwrap();
        s.update_rule(flow.id, &[swiggy], &Step::simple("", "Treats", &[]))
            .unwrap();
        let now = |s: &Store| {
            s.rules()
                .unwrap()
                .into_iter()
                .find(|r| r.id == flow.id)
                .unwrap()
        };
        assert!(now(&s).builtin && now(&s).changed);
        // Restoring built-ins does not add a second copy of an edited flow.
        assert_eq!(s.restore_builtins().unwrap(), 0);
        s.set_rule_name(flow.id, " Treats ").unwrap();
        assert_eq!(now(&s).name, "Treats");
        s.restore_rule(flow.id).unwrap();
        assert_eq!(now(&s), flow);
        assert_eq!(food(&s), before);
        let mine = s
            .add_rule(&[swiggy], &Step::simple("", "Mine", &[]))
            .unwrap();
        assert_eq!(s.rules().unwrap()[0].id, mine);
        assert!(s.restore_rule(mine).is_err());
    }

    #[test]
    fn a_rule_can_have_params_and_no_pattern() {
        let s = store();
        assert!(s.add_rule(&[], &Step::simple("", "All", &[])).is_err());
        let id = s
            .add_rule(&[], &Step::simple("-type:debit", "", &["spent".into()]))
            .unwrap();
        let tagged = |s: &Store| {
            s.stored_rows()
                .unwrap()
                .iter()
                .all(|r| r.tags.contains(&"spent".to_string()) == (r.txn.amount < 0))
        };
        assert!(tagged(&s));
        // Deleting a pattern leaves it alone.
        let p = s.add_pattern("Zed", &["ZZZ".into()]).unwrap();
        s.delete_pattern(p).unwrap();
        assert!(s.rules().unwrap().iter().any(|r| r.id == id));
        let (_, saved) =
            crate::backup::groups_and_rules(&s.patterns().unwrap(), &s.rules().unwrap());
        assert!(saved.iter().any(|r| r.patterns.is_empty()));
    }

    #[test]
    fn a_change_says_each_step_and_counts_the_rows() {
        let mut s = store();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let out = seen.clone();
        s.on_progress(move |p| out.lock().unwrap().push(p));
        let p = s.add_pattern("Zed", &["ZZZ".into()]).unwrap();
        s.add_regexes(p, &["YYY".into(), "ZZZ".into()]).unwrap();
        let of = s.stored_rows().unwrap().len();
        let seen = seen.lock().unwrap();
        let tasks: Vec<&str> = seen
            .iter()
            .filter_map(|p| match p {
                Progress::Task(t) => Some(t.as_str()),
                Progress::Count(..) => None,
            })
            .collect();
        assert!(tasks.contains(&"Creating pattern \"Zed\" with 1 regexes"));
        assert!(tasks.contains(&"Adding YYY to \"Zed\""));
        assert!(tasks.contains(&"\"Zed\" has ZZZ already"));
        assert!(seen.contains(&Progress::Count(of, of)));
        // Two regexes, one run of the rules. A new pattern has no rule, so it runs none.
        let checks = tasks.iter().filter(|t| t.starts_with("Checking")).count();
        assert_eq!(checks, 1);
    }

    #[test]
    fn categories_rename_and_delete_follow_to_rules_and_rows() {
        let s = store();
        s.rename_category("Food", "Eating").unwrap();
        assert_eq!(cats(&s)[0].as_deref(), Some("Eating"));
        assert!(s.rename_category("Eating", "Groceries").is_err());
        let id = s.stored_rows().unwrap()[1].id;
        s.set_txn_category(id, Some("Eating")).unwrap();
        let n = s.delete_category("Eating").unwrap();
        assert!(n >= 1);
        assert_eq!(cats(&s), [None, None, None]);
        assert!(!s.rules().unwrap().iter().any(|r| {
            rules::gives(&r.steps)
                .categories
                .contains(&"Eating".to_string())
        }));
        assert!(!s.categories().unwrap().iter().any(|c| c.0 == "Eating"));
    }

    #[test]
    fn editing_or_deleting_a_pattern_resorts_rows() {
        let s = store();
        let swiggy = s.find_pattern("Swiggy").unwrap().unwrap();
        s.update_pattern(swiggy, "Swiggy", &["MYSHOP".into()])
            .unwrap();
        assert_eq!(cats(&s), [None, None, Some("Food".into())]);
        assert!(
            !s.patterns()
                .unwrap()
                .iter()
                .find(|p| p.id == swiggy)
                .unwrap()
                .builtin
        );
        assert_eq!(s.delete_pattern(swiggy).unwrap(), 1);
        assert_eq!(cats(&s), [None, None, None]);
    }

    #[test]
    fn tags_rename_merge_and_delete() {
        let s = store();
        let swiggy = s.find_pattern("Swiggy").unwrap().unwrap();
        let r = s
            .add_rule(&[swiggy], &Step::simple("", "", &["a".into()]))
            .unwrap();
        s.set_tag_rules("b", &[r]).unwrap();
        assert_eq!(s.stored_rows().unwrap()[0].tags, ["a", "b"]);
        s.rename_tag("a", "b").unwrap();
        assert_eq!(s.stored_rows().unwrap()[0].tags, ["b"]);
        assert_eq!(s.rules_of_tag("b").unwrap(), [r]);
        s.delete_tag("b").unwrap();
        assert!(s.stored_rows().unwrap()[0].tags.is_empty());
        assert!(
            s.rules()
                .unwrap()
                .iter()
                .all(|x| x.id != r || rules::gives(&x.steps).tags.is_empty())
        );
    }

    #[test]
    fn a_later_import_is_sorted_and_edits_stay() {
        let mut s = store();
        let id = s.stored_rows().unwrap()[0].id;
        s.set_txn_category(id, Some("Gifts")).unwrap();
        let st = Statement {
            customer_id: "C".into(),
            account_no: "1".into(),
            opening: -4_000,
            closing: -4_500,
            txns: vec![Txn {
                date: NaiveDate::from_ymd_opt(2026, 1, 4).unwrap(),
                narration: "UPI-ZOMATO-D".into(),
                reference: String::new(),
                amount: -500,
                balance: -4_500,
            }],
        };
        s.import(Bank::Axis, &st, "y").unwrap();
        let rows = s.stored_rows().unwrap();
        assert_eq!(rows[3].category.as_deref(), Some("Food"));
        assert_eq!(rows[0].category.as_deref(), Some("Gifts"));
    }

    #[test]
    fn restoring_built_ins_puts_back_what_was_deleted() {
        let s = store();
        let swiggy = s.find_pattern("Swiggy").unwrap().unwrap();
        s.delete_pattern(swiggy).unwrap();
        assert_eq!(cats(&s)[0], None);
        assert!(s.restore_builtins().unwrap() >= 3);
        assert_eq!(cats(&s)[0].as_deref(), Some("Food"));
        assert_eq!(s.restore_builtins().unwrap(), 0);
    }
}
