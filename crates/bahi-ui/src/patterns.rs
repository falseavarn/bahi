//! The Categories screen: categories, patterns, rules and tags, with create, edit and delete
//! for each.
//!
//! A pattern is a label with regexes. It names the merchant of a narration and nothing more.
//! A rule takes the rows of one or more patterns through a flow of boxes: a box gives a category
//! and tags, or branches on a condition (amount, debit or credit, narration, date). Rules run in
//! list order: the first category a row gets stays, and every tag is added. The user's rules run
//! before the built-in ones. A row the user edited by hand is left alone until "Apply rules to
//! all rows". Rows that no pattern matches wait on the Patterns tab, under Unclassified.

use crate::{App, data::Data, theme};
use bahi_core::{
    filter::{RULE_PARAMS, RuleFilter},
    patterns::{self as core, Pattern},
    rules::{self, Probe, Rule, Step},
};
use eframe::egui::{self, Color32, RichText};
use egui_phosphor::regular as icon;
use fastframe_ui::{Combobox, Dialog};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Categories,
    Patterns,
    Rules,
    Tags,
}

/// A delete (or a big change) waiting for the user's answer.
enum Pending {
    Pattern {
        id: i64,
        label: String,
        /// Rules that take no other pattern.
        rules: usize,
    },
    Combine {
        ids: Vec<i64>,
        label: String,
    },
    Category {
        name: String,
        rules: usize,
    },
    Tag {
        name: String,
    },
    Rule {
        id: i64,
    },
    ApplyAll {
        edited: usize,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Flow {
    #[default]
    Debits,
    Credits,
}

/// The pattern dialog: new, or edit when `editing` is set.
#[derive(Default)]
struct PatForm {
    open: bool,
    editing: Option<i64>,
    label: String,
    /// One regex on each line.
    regexes: String,
    /// A narration to try the regexes on.
    sample: String,
    /// The rows the regexes match, newest first, with the inputs they were found from.
    found: Option<(String, Vec<usize>)>,
}

/// The edit mode of the pattern list: tick patterns, then combine them.
#[derive(Default)]
struct Combine {
    picked: Vec<i64>,
    /// The name of the combined pattern. Empty takes the first ticked label.
    name: String,
}

impl PatForm {
    fn list(&self) -> Vec<String> {
        self.regexes
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    }
}

/// The rows the patterns of a rule match, with the inputs they were found from.
type Matched = Option<(String, Vec<usize>)>;

/// The rule dialog: new, or edit when `editing` is set.
#[derive(Default)]
struct RuleForm {
    open: bool,
    editing: Option<i64>,
    patterns: Vec<i64>,
    /// Make a new pattern too, and give it to this rule.
    new_pattern: bool,
    label: String,
    regex: String,
    steps: Vec<Step>,
    /// Colors picked for tags that do not exist yet ("#RRGGBB").
    colors: HashMap<String, String>,
    matched: Matched,
}

impl RuleForm {
    /// A new rule, with one empty box to fill.
    fn new() -> RuleForm {
        RuleForm {
            open: true,
            steps: Step::simple("", "", &[]),
            ..Default::default()
        }
    }
}

fn scope_now(s: &State) -> String {
    format!(
        "{}|{}|{:?}|{}|{}|{}|{}",
        s.tab as u8,
        s.unclassified,
        s.selected,
        s.filter,
        s.pattern_filter,
        s.rule_filter,
        s.tag_filter
    )
}

/// The row the keyboard is on in the open list. Arrow keys move it, E edits, Delete deletes.
#[derive(Default)]
struct Nav {
    cursor: Option<usize>,
    /// The cursor moved this frame, so scroll to it.
    moved: bool,
    /// Tab, category and filters. The cursor resets when this changes.
    scope: String,
}

/// Arrow keys move the cursor in a list of `n` rows. E or Enter asks to edit, Delete or Backspace
/// asks to delete (the confirm dialog still asks). Escape clears the cursor. Off while a text
/// field has focus or a dialog is open. Returns (is_delete, row).
fn nav_keys(ui: &egui::Ui, nav: &mut Nav, n: usize, enabled: bool) -> Option<(bool, usize)> {
    use egui::Key;
    if nav.cursor.is_some_and(|c| c >= n) {
        nav.cursor = None;
    }
    if !enabled || n == 0 {
        return None;
    }
    let mut out = None;
    ui.input_mut(|i| {
        let none = egui::Modifiers::NONE;
        if i.consume_key(none, Key::ArrowDown) {
            nav.cursor = Some(nav.cursor.map_or(0, |c| (c + 1).min(n - 1)));
            nav.moved = true;
        }
        if i.consume_key(none, Key::ArrowUp) {
            nav.cursor = Some(nav.cursor.map_or(0, |c| c.saturating_sub(1)));
            nav.moved = true;
        }
        if i.consume_key(none, Key::Escape) {
            nav.cursor = None;
        }
        if let Some(c) = nav.cursor {
            if i.consume_key(none, Key::E) || i.consume_key(none, Key::Enter) {
                out = Some((false, c));
            } else if i.consume_key(none, Key::Delete) || i.consume_key(none, Key::Backspace) {
                out = Some((true, c));
            }
        }
    });
    out
}

/// Row hover, click and keyboard cursor in one place. True when the actions should show.
fn row_hot(ui: &mut egui::Ui, nav: &mut Nav, idx: usize, rect: egui::Rect, clicked: bool) -> bool {
    if clicked {
        nav.cursor = Some(idx);
    }
    let cur = nav.cursor == Some(idx);
    if cur || ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, 6.0, theme::RAISED);
    }
    if cur {
        if nav.moved {
            ui.scroll_to_rect(rect, None);
        }
        let bar = egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 6.0), egui::vec2(3.0, 24.0));
        ui.painter().rect_filled(bar, 2.0, theme::EMBER);
    }
    cur || ui.rect_contains_pointer(rect)
}

/// The category dialog: new, or rename when `old` is set.
#[derive(Default)]
struct CatForm {
    open: bool,
    old: Option<String>,
    name: String,
}

/// The tag dialog: new, or edit when `old` is set. `rules` are rule ids.
#[derive(Default)]
struct TagForm {
    open: bool,
    old: Option<String>,
    name: String,
    color: Option<String>,
    rules: Vec<i64>,
}

#[derive(Default)]
pub struct State {
    tab: Tab,
    /// The Patterns tab shows the rows that no pattern matches, instead of the pattern list.
    unclassified: bool,
    flow: Flow,
    pat_form: PatForm,
    combine: Option<Combine>,
    rule_form: RuleForm,
    /// Groups of rows no pattern matches. Built on demand, cleared when data changes.
    pub unmatched: Option<Vec<Unmatched>>,
    /// The merchant being typed for each group, by `Unmatched::key`.
    prompts: HashMap<String, Option<String>>,
    /// Skipped groups go to the back of the stack: a higher rank comes later. This session only.
    rank: HashMap<String, u32>,
    next_rank: u32,
    /// Groups finished this session.
    done: usize,
    /// The rows of the group on top of the stack: its key and the row indices.
    rows_cache: Option<(String, Vec<usize>)>,
    /// Category chosen on the Categories tab, and the text in its filter box.
    selected: Option<String>,
    filter: String,
    pattern_filter: String,
    rule_filter: String,
    /// Show only the patterns and rules that are not built-in.
    mine: bool,
    tag_filter: String,
    nav: Nav,
    dev_row: Option<usize>,
    cat_form: CatForm,
    tag_form: TagForm,
    /// Text of the last "restore built-in patterns" answer.
    note: Option<String>,
    confirm: Option<Pending>,
    /// The color being tried in the picker, and the tag it is for.
    pick: Option<(String, Color32)>,
}

#[derive(Clone)]
pub struct Unmatched {
    suggestion: String,
    sample: String,
    credit: bool,
    count: usize,
    /// Absolute total of the rows.
    total: i64,
}

impl Unmatched {
    /// A debit and a credit with the same regex are two groups.
    fn key(&self) -> String {
        format!("{}{}", if self.credit { '+' } else { '-' }, self.suggestion)
    }
}

impl State {
    /// A dialog is open, so list keys must not fire.
    fn busy(&self) -> bool {
        self.pat_form.open
            || self.rule_form.open
            || self.cat_form.open
            || self.tag_form.open
            || self.confirm.is_some()
    }

    /// Open the rule dialog for rows of the Transactions screen, by row id. It takes the
    /// patterns of the rows, and starts a new one from the narrations of the rows that have none
    /// (the regex is a guess for the user to edit). The category and tags are the ones every row
    /// has.
    pub fn start_rule(&mut self, data: &Data, ids: &[i64]) {
        let rows: Vec<&crate::data::Tx> = data.txs.iter().filter(|t| ids.contains(&t.id)).collect();
        let Some(first) = rows.first() else {
            return;
        };
        let mut f = RuleForm::new();
        // Rows with a pattern give their patterns. The others start a new one.
        let mut unnamed = Vec::new();
        for t in &rows {
            let found = t
                .merchant
                .as_ref()
                .and_then(|m| data.patterns.iter().find(|p| &p.label == m));
            match found {
                Some(p) if !f.patterns.contains(&p.id) => f.patterns.push(p.id),
                Some(_) => {}
                None => unnamed.push(*t),
            }
        }
        if let Some(one) = unnamed.first() {
            let mut parts: Vec<String> = unnamed
                .iter()
                .map(|t| core::suggest(&t.txn.narration))
                .collect();
            parts.sort();
            parts.dedup();
            f.new_pattern = true;
            f.label = core::guess_merchant(&one.txn.narration);
            f.regex = if parts.len() == 1 {
                parts.remove(0)
            } else {
                format!("(?:{})", parts.join("|"))
            };
        }
        let category = first
            .category
            .clone()
            .filter(|_| rows.iter().all(|t| t.category == first.category))
            .unwrap_or_default();
        let tags: Vec<String> = first
            .tags
            .iter()
            .filter(|g| rows.iter().all(|t| t.tags.contains(g)))
            .cloned()
            .collect();
        f.steps = Step::simple("", &category, &tags);
        self.tab = Tab::Rules;
        self.rule_form = f;
    }

    /// Dev only: `BAHI_TAB=1..5` picks the tab (5 is Unclassified), `BAHI_NEWPAT` opens a dialog:
    /// `cat`, `tag`, `rule` or anything else for a pattern.
    pub fn dev_hooks(&mut self) {
        match std::env::var("BAHI_TAB").ok().as_deref() {
            Some("2") => self.tab = Tab::Patterns,
            Some("3") => self.tab = Tab::Rules,
            Some("4") => self.tab = Tab::Tags,
            Some("5") => {
                self.tab = Tab::Patterns;
                self.unclassified = true;
            }
            _ => {}
        }
        self.dev_row = std::env::var("BAHI_ROW").ok().and_then(|v| v.parse().ok());
        match std::env::var("BAHI_NEWPAT").ok().as_deref() {
            Some("cat") => self.cat_form.open = true,
            Some("tag") => self.tag_form.open = true,
            Some("rule") => self.rule_form = RuleForm::new(),
            Some(_) => self.pat_form.open = true,
            None => {}
        }
    }
}

/// Groups of rows that no pattern matches, biggest first.
fn unmatched(app: &App) -> Vec<Unmatched> {
    let mut m: HashMap<String, Unmatched> = HashMap::new();
    for t in app
        .data
        .txs
        .iter()
        .filter(|t| t.merchant.is_none() && t.txn.amount != 0)
    {
        let u = Unmatched {
            suggestion: core::suggest(&t.txn.narration),
            sample: t.txn.narration.clone(),
            credit: t.txn.amount > 0,
            count: 0,
            total: 0,
        };
        let e = m.entry(u.key()).or_insert(u);
        e.count += 1;
        e.total += t.txn.amount.abs();
    }
    let mut v: Vec<Unmatched> = m.into_values().collect();
    v.sort_by(|a, b| b.total.cmp(&a.total).then(a.suggestion.cmp(&b.suggestion)));
    v
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.patterns.unmatched.is_none() {
        app.patterns.unmatched = Some(unmatched(app));
    }
    let count = |credit: bool| {
        app.patterns
            .unmatched
            .as_ref()
            .map_or(0, |l| l.iter().filter(|u| u.credit == credit).count())
    };
    let (debit_groups, credit_groups) = (count(false), count(true));
    let (debits, credits) = (
        format!("Debits ({debit_groups})"),
        format!("Credits ({credit_groups})"),
    );
    ui.horizontal(|ui| {
        theme::choice(
            ui,
            &mut app.patterns.tab,
            &[
                (Tab::Categories, "Categories"),
                (Tab::Patterns, "Patterns"),
                (Tab::Rules, "Rules"),
                (Tab::Tags, "Tags"),
            ],
        );
        if app.patterns.tab == Tab::Patterns {
            ui.add_space(12.0);
            let all = "All patterns".to_string();
            let left = format!("Unclassified ({})", debit_groups + credit_groups);
            let mut which = app.patterns.unclassified;
            theme::choice(ui, &mut which, &[(false, &all), (true, &left)]);
            app.patterns.unclassified = which;
            if which {
                ui.add_space(12.0);
                theme::choice(
                    ui,
                    &mut app.patterns.flow,
                    &[(Flow::Debits, &debits), (Flow::Credits, &credits)],
                );
            }
        }
    });
    let scope = scope_now(&app.patterns);
    if app.patterns.nav.scope != scope {
        app.patterns.nav = Nav {
            scope,
            ..Default::default()
        };
    }
    // Dev only: BAHI_ROW=n puts the keyboard cursor on row n once the list has drawn.
    if app.patterns.nav.scope == scope_now(&app.patterns)
        && (app.patterns.tab != Tab::Categories || app.patterns.selected.is_some())
        && let Some(n) = app.patterns.dev_row.take()
    {
        app.patterns.nav.cursor = Some(n);
    }
    egui::ScrollArea::vertical()
        .id_salt("categories_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| match app.patterns.tab {
            Tab::Categories => categories_view(app, ui),
            Tab::Patterns if app.patterns.unclassified => not_matched(app, ui),
            Tab::Patterns => patterns_view(app, ui),
            Tab::Rules => rules_view(app, ui),
            Tab::Tags => tags_view(app, ui),
        });
    let ctx = ui.ctx().clone();
    pattern_dialog(app, &ctx);
    rule_dialog(app, &ctx);
    category_dialog(app, &ctx);
    tag_dialog(app, &ctx);
    confirm_dialog(app, &ctx);
}

/// Ask before any delete, and before a change that drops hand edits. It runs only when the user
/// confirms.
fn confirm_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(pending) = &app.patterns.confirm else {
        return;
    };
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let (title, text, ok_text) = match pending {
        Pending::Pattern { label, rules, .. } => (
            "Delete this pattern?",
            format!(
                "\"{label}\" goes, with {} only it. Its rows go to the next pattern that matches, or to Unclassified.",
                plural(*rules, "rule that uses", "rules that use")
            ),
            "Delete",
        ),
        Pending::Combine { ids, label } => (
            "Combine these patterns?",
            format!(
                "{} patterns become \"{label}\". Their rules then apply to the rows of all of them, and the first rule with a category wins. You cannot undo this.",
                ids.len()
            ),
            "Combine",
        ),
        Pending::Category { name, rules } => (
            "Delete this category?",
            format!(
                "\"{name}\" goes from {}, and every row that has it becomes Uncategorized. A rule that gave only this category is deleted.",
                plural(*rules, "rule", "rules")
            ),
            "Delete",
        ),
        Pending::Tag { name } => (
            "Delete this tag?",
            format!("\"{name}\" leaves every row, every rule and the color list. This includes tags you added by hand."),
            "Delete",
        ),
        Pending::Rule { .. } => (
            "Delete this rule?",
            "Rows it sorted get their category and tags from the other rules. Rows you edited by hand stay as they are.".to_string(),
            "Delete",
        ),
        Pending::ApplyAll { edited } => (
            "Apply the rules to every row?",
            format!(
                "Every row gets the category and tags that the rules give. {} you edited by hand will lose those edits.",
                plural(*edited, "row", "rows")
            ),
            "Apply to all rows",
        ),
    };
    let mut open = true;
    let mut ask = fastframe_ui::AlertDialog::new("confirm_delete")
        .title(title)
        .description(text)
        .confirm()
        .ok_text(ok_text);
    if !matches!(pending, Pending::Combine { .. }) {
        ask = ask.destructive();
    }
    let answer = ask.show(ctx, &mut open);
    if answer.action.is_none() && open {
        return;
    }
    let ok = answer.action == Some(fastframe_ui::AlertDialogAction::Ok);
    let pending = app.patterns.confirm.take();
    if !ok {
        return;
    }
    let result = match pending {
        Some(Pending::Pattern { id, .. }) => app.store.delete_pattern(id).map(|_| ()),
        Some(Pending::Combine { ids, label }) => app
            .store
            .combine_patterns(&ids, &label)
            .map(|_| app.patterns.combine = None),
        Some(Pending::Category { name, .. }) => app.store.delete_category(&name).map(|_| ()),
        Some(Pending::Tag { name }) => app.store.delete_tag(&name),
        Some(Pending::Rule { id }) => app.store.delete_rule(id),
        Some(Pending::ApplyAll { .. }) => app.store.apply_rules(true).map(|_| ()),
        None => Ok(()),
    };
    if let Err(e) = result {
        app.error = Some(e);
    }
    app.reload();
}

/// The names of all categories, from the store.
fn category_names(app: &App) -> Vec<String> {
    app.data.categories.iter().map(|c| c.0.clone()).collect()
}

/// Master and detail: the category list on the left, the rules of the chosen category on the right.
fn categories_view(app: &mut App, ui: &mut egui::Ui) {
    let cats = app.data.categories.clone();
    if cats.is_empty() {
        ui.label(theme::muted("No categories yet."));
        if ui.add(theme::primary_button("New category")).clicked() {
            app.patterns.cat_form = CatForm {
                open: true,
                ..Default::default()
            };
        }
        return;
    }
    // Rows in each category, from the rows as they are now.
    let mut rows: HashMap<String, usize> = HashMap::new();
    for c in app.data.txs.iter().filter_map(|t| t.category.clone()) {
        *rows.entry(c).or_default() += 1;
    }
    let s = &mut app.patterns;
    if s.selected
        .as_ref()
        .is_none_or(|c| !cats.iter().any(|x| &x.0 == c))
    {
        // Start on the category with the most rows. `rev` makes a tie go to the first name.
        s.selected = cats
            .iter()
            .rev()
            .max_by_key(|c| rows.get(&c.0).copied().unwrap_or(0))
            .map(|c| c.0.clone());
    }
    let selected = s.selected.clone().unwrap_or_default();
    let uncategorized = app.data.txs.iter().filter(|t| t.category.is_none()).count();
    let mut act: Option<Act> = None;
    let mut pick: Option<String> = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        ui.vertical(|ui| {
            ui.set_width(250.0);
            ui.add(
                fastframe_ui::Input::new(&mut app.patterns.filter)
                    .placeholder("Filter categories")
                    .width(250.0),
            );
            ui.add_space(6.0);
            if ui
                .add(fastframe_ui::Button::new("New category").small())
                .clicked()
            {
                app.patterns.cat_form = CatForm {
                    open: true,
                    ..Default::default()
                };
            }
            ui.add_space(6.0);
            let f = app.patterns.filter.to_lowercase();
            // Categories with rows come first. Each part stays in name order.
            let mut shown: Vec<&(String, usize)> = cats
                .iter()
                .filter(|c| c.0.to_lowercase().contains(&f))
                .collect();
            shown.sort_by_key(|c| !rows.contains_key(&c.0));
            for (name, _) in shown {
                let n = rows.get(name).copied().unwrap_or(0);
                if category_row(ui, name, n, *name == selected) {
                    pick = Some(name.clone());
                }
            }
            ui.add_space(8.0);
            ui.label(theme::muted(format!("{uncategorized} rows are Uncategorized.")).size(12.0));
        });
        ui.vertical(|ui| {
            let n = cats.iter().find(|c| c.0 == selected).map_or(0, |c| c.1);
            let r = rows.get(&selected).copied().unwrap_or(0);
            category_detail(app, ui, &selected, n, r, &mut act);
        });
    });
    if pick.is_some() {
        app.patterns.selected = pick;
    }
    do_act(app, act);
}

/// One category in the list: name, count, and an Ember bar when chosen. True when clicked.
fn category_row(ui: &mut egui::Ui, name: &str, n: usize, chosen: bool) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
    let p = ui.painter();
    if chosen || resp.hovered() {
        p.rect_filled(
            rect,
            6.0,
            if chosen {
                theme::RAISED
            } else {
                theme::RAISED.gamma_multiply(0.5)
            },
        );
    }
    if chosen {
        let bar = egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 7.0), egui::vec2(3.0, 20.0));
        p.rect_filled(bar, 2.0, theme::EMBER);
    }
    let font = egui::FontId::proportional(14.0);
    let color = if chosen {
        Color32::WHITE
    } else if n == 0 {
        theme::MUTED
    } else {
        theme::CANVAS
    };
    p.text(
        rect.left_center() + egui::vec2(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        name,
        font,
        color,
    );
    p.text(
        rect.right_center() - egui::vec2(12.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        n.to_string(),
        egui::FontId::monospace(12.0),
        theme::MUTED,
    );
    resp.clicked()
}

/// The chosen category: its title and actions, then one quiet row for each rule that gives it.
fn category_detail(
    app: &mut App,
    ui: &mut egui::Ui,
    cat: &str,
    n: usize,
    rows: usize,
    act: &mut Option<Act>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(cat).size(22.0).strong());
        ui.label(theme::muted(format!(
            "{rows} {}, {n} {}",
            if rows == 1 { "row" } else { "rows" },
            if n == 1 { "rule" } else { "rules" }
        )));
        ui.add_space(8.0);
        if ui
            .add(fastframe_ui::Button::new("New rule for this category"))
            .clicked()
        {
            *act = Some(Act::NewRule(Some(cat.to_string())));
        }
        ui.menu_button("\u{22EF}", |ui| {
            if ui.button("Rename category").clicked() {
                *act = Some(Act::RenameCategory(cat.to_string()));
                ui.close();
            }
            if ui
                .button(
                    RichText::new("Delete category")
                        .color(egui::Color32::from_rgb(0xEF, 0x44, 0x44)),
                )
                .clicked()
            {
                *act = Some(Act::DeleteCategory(cat.to_string(), n));
                ui.close();
            }
        });
    });
    theme::hint(
        ui,
        "Rules give a category to rows. Make and order them on the Rules tab. Up and Down pick a row, E edits it, Delete removes it.",
    );
    ui.add_space(6.0);
    let list: Vec<Rule> = app
        .data
        .rules
        .iter()
        .filter(|r| rules::gives(&r.steps).categories.iter().any(|c| c == cat))
        .cloned()
        .collect();
    if list.is_empty() {
        ui.add_space(16.0);
        ui.label(theme::muted(
            "No rule gives this category. Rows get it only when you set it by hand.",
        ));
        return;
    }
    rule_header(ui, false);
    let mut nav = std::mem::take(&mut app.patterns.nav);
    let enabled = !ui.ctx().egui_wants_keyboard_input() && !app.patterns.busy();
    let key = nav_keys(ui, &mut nav, list.len(), enabled);
    for (i, r) in list.iter().enumerate() {
        rule_row(ui, r, &app.data, false, act, &mut nav, i, 0);
    }
    nav.moved = false;
    app.patterns.nav = nav;
    if let Some((del, i)) = key {
        *act = Some(if del {
            Act::DeleteRule(list[i].id)
        } else {
            Act::EditRule(list[i].clone())
        });
    }
}

/// What a click on a row or card asked for.
enum Act {
    EditPattern(Pattern),
    DeletePattern(Pattern),
    EditRule(Rule),
    DeleteRule(i64),
    MoveRule(i64, bool),
    /// A new rule. The category, when given, is filled in.
    NewRule(Option<String>),
    RenameCategory(String),
    DeleteCategory(String, usize),
}

fn do_act(app: &mut App, act: Option<Act>) {
    let Some(act) = act else {
        return;
    };
    match act {
        Act::EditPattern(p) => {
            app.patterns.pat_form = PatForm {
                open: true,
                editing: Some(p.id),
                label: p.label,
                regexes: p.regexes.join("\n"),
                ..Default::default()
            }
        }
        Act::DeletePattern(p) => {
            let rules = app
                .data
                .rules
                .iter()
                .filter(|r| r.patterns == [p.id])
                .count();
            app.patterns.confirm = Some(Pending::Pattern {
                id: p.id,
                label: p.label,
                rules,
            })
        }
        Act::EditRule(r) => {
            app.patterns.rule_form = RuleForm {
                open: true,
                editing: Some(r.id),
                patterns: r.patterns,
                steps: r.steps,
                ..Default::default()
            }
        }
        Act::DeleteRule(id) => app.patterns.confirm = Some(Pending::Rule { id }),
        Act::MoveRule(id, up) => {
            if let Err(e) = app.store.move_rule(id, up) {
                app.error = Some(e);
            }
            app.reload();
        }
        Act::NewRule(category) => {
            app.patterns.tab = Tab::Rules;
            let mut f = RuleForm::new();
            f.steps = Step::simple("", category.as_deref().unwrap_or(""), &[]);
            app.patterns.rule_form = f;
        }
        Act::RenameCategory(c) => {
            app.patterns.cat_form = CatForm {
                open: true,
                name: c.clone(),
                old: Some(c),
            }
        }
        Act::DeleteCategory(name, rules) => {
            app.patterns.confirm = Some(Pending::Category { name, rules })
        }
    }
}

/// A child Ui that fills one cell, centered vertically.
fn cell(ui: &mut egui::Ui, r: egui::Rect) -> egui::Ui {
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    )
}

const KEY_HINT: &str = "Up and Down pick a row, E edits it, Delete removes it, Esc lets go.";

// ---- Patterns ----

const PAT_LABEL: f32 = 220.0;
const PAT_RULES: f32 = 90.0;
const PAT_ACTIONS: f32 = 110.0;

/// The column rects of a pattern row: label, regexes, rule count, actions.
fn pattern_cols(rect: egui::Rect) -> [egui::Rect; 4] {
    let (x0, x1) = (rect.min.x + 10.0, rect.max.x - 10.0);
    let regex_w = (x1 - x0 - PAT_LABEL - PAT_RULES - PAT_ACTIONS - 24.0).max(80.0);
    let col = |x: f32, w: f32| {
        egui::Rect::from_min_size(egui::pos2(x, rect.min.y), egui::vec2(w, rect.height()))
    };
    let regex_x = x0 + PAT_LABEL + 8.0;
    let rules_x = regex_x + regex_w + 8.0;
    [
        col(x0, PAT_LABEL),
        col(regex_x, regex_w),
        col(rules_x, PAT_RULES),
        col(x1 - PAT_ACTIONS, PAT_ACTIONS),
    ]
}

fn pattern_header(ui: &mut egui::Ui) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    let [label, regex, rules, _] = pattern_cols(rect);
    for (r, t) in [(label, "Label"), (regex, "Regexes"), (rules, "Rules")] {
        cell(ui, r).label(theme::muted(t).size(12.0));
    }
}

/// A pattern: label, regexes, how many rules use it. Edit and Delete show while the pointer or
/// the keyboard cursor is on the row. In edit mode (`picked` is set) the row has a tick box
/// instead. Returns true when the tick changed.
fn pattern_row(
    ui: &mut egui::Ui,
    p: &Pattern,
    rules: usize,
    act: &mut Option<Act>,
    nav: &mut Nav,
    idx: usize,
    picked: Option<bool>,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let hot = row_hot(ui, nav, idx, rect, resp.clicked());
    let [label, regex, rule_col, actions] = pattern_cols(rect);
    let mut l = cell(ui, label);
    let mut toggled = picked.is_some() && resp.clicked();
    if let Some(mut on) = picked {
        toggled |= l
            .add(
                fastframe_ui::Toggle::new(&mut on, "")
                    .style(&fastframe_ui::toggle_styles::Checkbox),
            )
            .changed();
    }
    l.add(egui::Label::new(RichText::new(&p.label).size(14.0)).truncate());
    if p.builtin {
        l.label(theme::muted("built-in").size(11.0));
    }
    let shown = match p.regexes.len() {
        0 => String::new(),
        1 => p.regexes[0].clone(),
        n => format!("{}  (+{} more)", p.regexes[0], n - 1),
    };
    cell(ui, regex)
        .add(
            egui::Label::new(
                RichText::new(shown)
                    .monospace()
                    .size(12.0)
                    .color(theme::MUTED),
            )
            .truncate(),
        )
        .on_hover_text(p.regexes.join("\n"));
    cell(ui, rule_col).label(
        theme::muted(if rules == 0 {
            "none".to_string()
        } else {
            rules.to_string()
        })
        .size(12.0),
    );
    if hot && picked.is_none() {
        let mut a = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(actions)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if a.add(
            fastframe_ui::Button::new("Delete")
                .small()
                .tint(fastframe_ui::Tint::Danger),
        )
        .clicked()
        {
            *act = Some(Act::DeletePattern(p.clone()));
        }
        if a.add(fastframe_ui::Button::new("Edit").small()).clicked() {
            *act = Some(Act::EditPattern(p.clone()));
        }
    }
    toggled
}

fn only_mine(ui: &mut egui::Ui, mine: &mut bool, hint: &str) {
    ui.add(
        fastframe_ui::Toggle::new(mine, "Only mine").style(&fastframe_ui::toggle_styles::Checkbox),
    )
    .on_hover_text(hint);
}

fn patterns_view(app: &mut App, ui: &mut egui::Ui) {
    if let Some(c) = &mut app.patterns.combine {
        c.picked
            .retain(|id| app.data.patterns.iter().any(|p| p.id == *id));
    }
    let editing = app.patterns.combine.is_some();
    ui.horizontal(|ui| {
        if !editing {
            if ui.add(theme::primary_button("New pattern")).clicked() {
                app.patterns.pat_form = PatForm {
                    open: true,
                    ..Default::default()
                };
            }
            if ui
                .add(fastframe_ui::Button::new("Edit"))
                .on_hover_text("Tick patterns to combine them")
                .clicked()
            {
                app.patterns.combine = Some(Combine::default());
            }
        }
        ui.add(
            fastframe_ui::Input::new(&mut app.patterns.pattern_filter)
                .placeholder("Filter by label or regex")
                .width(if editing { 320.0 } else { 260.0 }),
        );
        only_mine(ui, &mut app.patterns.mine, "Hide the built-in patterns");
        if editing {
            return;
        }
        if ui
            .add(fastframe_ui::Button::new("Restore built-in patterns").small())
            .on_hover_text("Adds back a built-in pattern or rule that you deleted or changed. Your changes stay.")
            .clicked()
        {
            app.patterns.note = Some(match app.store.restore_builtins() {
                Ok(0) => "Every built-in pattern and rule is here already.".to_string(),
                Ok(n) => format!("{n} built-in patterns and rules came back."),
                Err(e) => e,
            });
            app.reload();
        }
        if let Some(n) = &app.patterns.note {
            ui.label(theme::muted(n).size(12.0));
        }
    });
    if editing {
        combine_bar(app, ui);
        theme::hint(
            ui,
            "Tick two or more patterns. Their regexes join under one name, and their rules take the combined pattern.",
        );
    } else {
        theme::hint(
            ui,
            format!(
                "A pattern names a merchant. Give rows a category or tags with a rule. {KEY_HINT}"
            ),
        );
    }
    ui.add_space(6.0);
    let f = app.patterns.pattern_filter.to_lowercase();
    let mut rows: Vec<Pattern> = app
        .data
        .patterns
        .iter()
        .filter(|p| !(app.patterns.mine && p.builtin))
        .filter(|p| {
            f.is_empty()
                || p.label.to_lowercase().contains(&f)
                || p.regexes.iter().any(|r| r.to_lowercase().contains(&f))
        })
        .cloned()
        .collect();
    rows.sort_by_key(|p| p.label.to_lowercase());
    pattern_header(ui);
    let mut act = None;
    let mut nav = std::mem::take(&mut app.patterns.nav);
    let enabled = !ui.ctx().egui_wants_keyboard_input() && !app.patterns.busy();
    let key = nav_keys(ui, &mut nav, rows.len(), enabled);
    let mut toggle = None;
    // A click on the text of a row is a click on the row, not a text selection.
    ui.style_mut().interaction.selectable_labels = false;
    for (i, p) in rows.iter().enumerate() {
        let n = app
            .data
            .rules
            .iter()
            .filter(|r| r.patterns.contains(&p.id))
            .count();
        let picked = app
            .patterns
            .combine
            .as_ref()
            .map(|c| c.picked.contains(&p.id));
        if pattern_row(ui, p, n, &mut act, &mut nav, i, picked) {
            toggle = Some(p.id);
        }
    }
    nav.moved = false;
    app.patterns.nav = nav;
    if let Some((del, i)) = key {
        if editing {
            // E or Enter ticks the row. Nothing is deleted in edit mode.
            if !del {
                toggle = Some(rows[i].id);
            }
        } else {
            act = Some(if del {
                Act::DeletePattern(rows[i].clone())
            } else {
                Act::EditPattern(rows[i].clone())
            });
        }
    }
    if let (Some(id), Some(c)) = (toggle, &mut app.patterns.combine) {
        match c.picked.iter().position(|x| *x == id) {
            Some(at) => {
                c.picked.remove(at);
            }
            None => c.picked.push(id),
        }
    }
    if rows.is_empty() {
        ui.label(theme::muted(if f.is_empty() {
            "You have no patterns of your own yet. Press New pattern, or name a merchant under Unclassified."
        } else {
            "No pattern matches the filter."
        }));
    }
    do_act(app, act);
}

/// The bar of the edit mode: how many are ticked, the new name, Combine and Done.
fn combine_bar(app: &mut App, ui: &mut egui::Ui) {
    let data = &app.data;
    let Some(c) = &mut app.patterns.combine else {
        return;
    };
    let first = c
        .picked
        .first()
        .map(|id| data.pattern_label(*id).to_string());
    let mut ask = None;
    let mut done = false;
    ui.horizontal(|ui| {
        ui.label(format!("{} ticked", c.picked.len()));
        ui.add(
            fastframe_ui::Input::new(&mut c.name)
                .placeholder(first.as_deref().unwrap_or("Name of the combined pattern"))
                .width(260.0),
        );
        let label = match c.name.trim() {
            "" => first.clone().unwrap_or_default(),
            name => name.to_string(),
        };
        let taken = data
            .patterns
            .iter()
            .any(|p| p.label.eq_ignore_ascii_case(&label) && !c.picked.contains(&p.id));
        let ready = c.picked.len() >= 2 && !taken;
        if ui
            .add_enabled(ready, theme::submit_button(ready, "Combine"))
            .clicked()
        {
            ask = Some(Pending::Combine {
                ids: c.picked.clone(),
                label: label.clone(),
            });
        }
        done = ui.add(fastframe_ui::Button::new("Done")).clicked();
        if taken {
            ui.label(RichText::new(format!("\"{label}\" is another pattern.")).color(theme::WARN));
        }
    });
    if ask.is_some() {
        app.patterns.confirm = ask;
    }
    if done {
        app.patterns.combine = None;
    }
}

// ---- Rules ----

const R_NUM: f32 = 48.0;
const R_ACT: f32 = 190.0;

/// The column rects of a rule row: order number, pattern, filter, category, tags, actions. The
/// number and category columns are zero wide when `full` is false (the category pane). The text
/// columns share the width, so a wide window has no empty half.
fn rule_cols(rect: egui::Rect, full: bool) -> [egui::Rect; 6] {
    let (x0, x1) = (rect.min.x + 10.0, rect.max.x - 10.0);
    let num_w = if full { R_NUM } else { 0.0 };
    let gaps = if full { 4.0 } else { 3.0 } * 8.0;
    let flex = (x1 - x0 - num_w - R_ACT - gaps).max(300.0);
    let (pat_w, filt_w, cat_w) = if full {
        (flex * 0.28, flex * 0.25, flex * 0.21)
    } else {
        (flex * 0.36, flex * 0.32, 0.0)
    };
    let col = |x: f32, w: f32| {
        egui::Rect::from_min_size(egui::pos2(x, rect.min.y), egui::vec2(w, rect.height()))
    };
    let pat_x = x0 + num_w;
    let filt_x = pat_x + pat_w + 8.0;
    let cat_x = filt_x + filt_w + 8.0;
    let tags_x = cat_x + if full { cat_w + 8.0 } else { 0.0 };
    let tags_w = (x1 - R_ACT - 8.0 - tags_x).max(60.0);
    [
        col(x0, num_w),
        col(pat_x, pat_w),
        col(filt_x, filt_w),
        col(cat_x, cat_w),
        col(tags_x, tags_w),
        col(x1 - R_ACT, R_ACT),
    ]
}

fn rule_header(ui: &mut egui::Ui, full: bool) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    let [num, pat, filt, cat, tags, _] = rule_cols(rect, full);
    let mut cols = vec![(pat, "Pattern"), (filt, "Only when"), (tags, "Adds tags")];
    if full {
        cols.push((num, "Order"));
        cols.push((cat, "Gives category"));
    }
    for (r, t) in cols {
        cell(ui, r).label(theme::muted(t).size(12.0));
    }
}

/// A rule: pattern, filter, category, tags. Move, Edit and Delete show while the pointer or the
/// keyboard cursor is on the row. `position` is the place in the whole list (from 1), for the
/// order column; moving is on only when `full` is true and the list is not filtered.
#[allow(clippy::too_many_arguments)]
fn rule_row(
    ui: &mut egui::Ui,
    r: &Rule,
    data: &Data,
    full: bool,
    act: &mut Option<Act>,
    nav: &mut Nav,
    idx: usize,
    position: usize,
) {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let hot = row_hot(ui, nav, idx, rect, resp.clicked());
    let [num, pat, filt, cat, tags, actions] = rule_cols(rect, full);
    if full && position > 0 {
        cell(ui, num).label(theme::num(position.to_string(), Some(theme::MUTED)).size(12.0));
    }
    let mut p = cell(ui, pat);
    p.add(egui::Label::new(RichText::new(data.rule_label(r)).size(14.0)).truncate());
    if r.builtin {
        p.label(theme::muted("built-in").size(11.0));
    }
    let gives = rules::gives(&r.steps);
    let filter = if gives.conditions.is_empty() {
        "Always".to_string()
    } else {
        gives.conditions.join(", ")
    };
    cell(ui, filt)
        .add(
            egui::Label::new(
                RichText::new(&filter)
                    .monospace()
                    .size(12.0)
                    .color(theme::MUTED),
            )
            .truncate(),
        )
        .on_hover_text(if gives.conditions.is_empty() {
            "Every row of the pattern"
        } else {
            &filter
        });
    if full {
        let text = if gives.categories.is_empty() {
            "No category".to_string()
        } else {
            gives.categories.join(", ")
        };
        cell(ui, cat).add(egui::Label::new(theme::muted(text).size(13.0)).truncate());
    }
    let mut t = cell(ui, tags);
    for tag in gives.tags.iter().take(4) {
        theme::dot(&mut t, data.tag_color(tag));
        t.label(theme::muted(tag).size(12.0));
        t.add_space(4.0);
    }
    if hot {
        let mut a = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(actions)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if a.add(
            fastframe_ui::Button::new("Delete")
                .small()
                .tint(fastframe_ui::Tint::Danger),
        )
        .clicked()
        {
            *act = Some(Act::DeleteRule(r.id));
        }
        if a.add(fastframe_ui::Button::new("Edit").small()).clicked() {
            *act = Some(Act::EditRule(r.clone()));
        }
        if position > 0 {
            if a.add(fastframe_ui::Button::new(icon::ARROW_FAT_DOWN).small())
                .on_hover_text("Run later")
                .clicked()
            {
                *act = Some(Act::MoveRule(r.id, false));
            }
            if a.add(fastframe_ui::Button::new(icon::ARROW_FAT_UP).small())
                .on_hover_text("Run earlier")
                .clicked()
            {
                *act = Some(Act::MoveRule(r.id, true));
            }
        }
    }
}

fn rules_view(app: &mut App, ui: &mut egui::Ui) {
    let mut apply_all = false;
    ui.horizontal(|ui| {
        if ui.add(theme::primary_button("New rule")).clicked() {
            app.patterns.rule_form = RuleForm::new();
        }
        ui.add(
            fastframe_ui::Input::new(&mut app.patterns.rule_filter)
                .placeholder("Filter by pattern, filter, category or tag")
                .width(320.0),
        );
        only_mine(ui, &mut app.patterns.mine, "Hide the built-in rules");
        apply_all = ui
            .add(fastframe_ui::Button::new("Apply rules to all rows").small())
            .on_hover_text("Rules change only rows you never edited. This also puts the rules on rows you edited by hand.")
            .clicked();
    });
    theme::hint(
        ui,
        format!(
            "A row goes through every rule. The first rule with a category sets it, and every rule adds its tags. Your rules run first. Rows you edited by hand are left alone. {KEY_HINT}"
        ),
    );
    ui.add_space(6.0);
    let f = app.patterns.rule_filter.to_lowercase();
    // Moving is off while the list is cut down, because the neighbors are not on screen.
    let filtered = !f.is_empty() || app.patterns.mine;
    let list: Vec<(usize, Rule)> = app
        .data
        .rules
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, r)| !(app.patterns.mine && r.builtin))
        .filter(|(_, r)| {
            f.is_empty() || app.data.rule_label(r).to_lowercase().contains(&f) || {
                let g = rules::gives(&r.steps);
                g.conditions
                    .iter()
                    .chain(&g.categories)
                    .chain(&g.tags)
                    .any(|t| t.to_lowercase().contains(&f))
            }
        })
        .collect();
    if app.data.rules.is_empty() {
        ui.add_space(16.0);
        ui.label(RichText::new("No rules yet").size(18.0));
        ui.label(theme::muted("A rule needs a pattern and gives rows a category or tags. Press New rule, or tick rows on Transactions and choose Make a rule."));
        return;
    }
    rule_header(ui, true);
    let mut act = None;
    let mut nav = std::mem::take(&mut app.patterns.nav);
    let enabled = !ui.ctx().egui_wants_keyboard_input() && !app.patterns.busy();
    let key = nav_keys(ui, &mut nav, list.len(), enabled);
    for (i, (pos, r)) in list.iter().enumerate() {
        // Moving is off while the list is filtered, because the neighbors are not on screen.
        rule_row(
            ui,
            r,
            &app.data,
            true,
            &mut act,
            &mut nav,
            i,
            if filtered { 0 } else { pos + 1 },
        );
    }
    nav.moved = false;
    app.patterns.nav = nav;
    if let Some((del, i)) = key {
        act = Some(if del {
            Act::DeleteRule(list[i].1.id)
        } else {
            Act::EditRule(list[i].1.clone())
        });
    }
    if list.is_empty() {
        ui.label(theme::muted("No rule matches the filter."));
    }
    if apply_all {
        let edited = app.data.txs.iter().filter(|t| t.edited).count();
        app.patterns.confirm = Some(Pending::ApplyAll { edited });
    }
    do_act(app, act);
}

/// Every tag as a quiet row: color dot, name, counts. Edit and Delete show on hover.
fn tags_view(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if ui.add(theme::primary_button("New tag")).clicked() {
            app.patterns.tag_form = TagForm {
                open: true,
                ..Default::default()
            };
        }
        if !app.data.tags.is_empty() {
            ui.add(
                fastframe_ui::Input::new(&mut app.patterns.tag_filter)
                    .placeholder("Filter tags")
                    .width(320.0),
            );
        }
    });
    if app.data.tags.is_empty() {
        ui.label(theme::muted("No tags yet."));
        return;
    }
    theme::hint(
        ui,
        "A tag goes on rows by hand, or by a rule that lists it. Click a dot to change its color. Up and Down pick a row, E edits it, Delete removes it.",
    );
    ui.add_space(6.0);
    let f = app.patterns.tag_filter.to_lowercase();
    let tags: Vec<(String, usize)> = app
        .data
        .tags
        .iter()
        .filter(|t| t.0.to_lowercase().contains(&f))
        .cloned()
        .collect();
    let mut action = None;
    let mut edit: Option<String> = None;
    let mut delete: Option<String> = None;
    let mut nav = std::mem::take(&mut app.patterns.nav);
    let enabled = !ui.ctx().egui_wants_keyboard_input() && !app.patterns.busy();
    if let Some((del, i)) = nav_keys(ui, &mut nav, tags.len(), enabled) {
        if del {
            delete = Some(tags[i].0.clone());
        } else {
            edit = Some(tags[i].0.clone());
        }
    }
    for (idx, (tag, n)) in tags.iter().enumerate() {
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
        let hot = row_hot(ui, &mut nav, idx, rect, resp.clicked());
        let rules = app.store.rules_of_tag(tag).unwrap_or_default();
        let r = |x: f32, w: f32| {
            egui::Rect::from_min_size(
                egui::pos2(rect.min.x + x, rect.min.y),
                egui::vec2(w, rect.height()),
            )
        };
        let current = app.data.tag_color(tag);
        let mut dot_ui = cell(ui, r(6.0, 40.0));
        let dot = match current {
            Some(c) => RichText::new("\u{25CF}").color(c).size(16.0),
            None => RichText::new("\u{25CB}").color(theme::MUTED).size(16.0),
        };
        dot_ui.menu_button(dot, |ui| color_menu(app, ui, tag, current, &mut action));
        cell(ui, r(50.0, 240.0)).add(egui::Label::new(RichText::new(tag).size(14.0)).truncate());
        let counts = format!(
            "{n} {}, {} {}",
            if *n == 1 { "row" } else { "rows" },
            rules.len(),
            if rules.len() == 1 { "rule" } else { "rules" }
        );
        cell(ui, r(300.0, 220.0)).label(theme::muted(counts).size(12.0));
        if hot {
            let mut a = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r(rect.width() - 120.0, 110.0))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            if a.add(
                fastframe_ui::Button::new("Delete")
                    .small()
                    .tint(fastframe_ui::Tint::Danger),
            )
            .clicked()
            {
                delete = Some(tag.clone());
            }
            if a.add(fastframe_ui::Button::new("Edit").small()).clicked() {
                edit = Some(tag.clone());
            }
        }
        if edit.as_deref() == Some(tag.as_str()) {
            app.patterns.tag_form = TagForm {
                open: true,
                old: Some(tag.clone()),
                name: tag.clone(),
                color: app.data.tag_colors.get(tag).cloned(),
                rules,
            };
        }
    }
    nav.moved = false;
    app.patterns.nav = nav;
    if let Some(name) = delete {
        app.patterns.confirm = Some(Pending::Tag { name });
    }
    apply_color(app, action);
}

/// A category dropdown that also takes a new name. Nothing is saved here: the rule makes the
/// category when it is saved.
fn category_picker(
    ui: &mut egui::Ui,
    salt: impl egui::AsIdSalt,
    value: &mut Option<String>,
    cats: &[String],
    width: f32,
) {
    let mut items: Vec<(String, String)> = cats.iter().map(|c| (c.clone(), c.clone())).collect();
    if let Some(v) = value.as_ref().filter(|v| !cats.contains(v)) {
        items.push((v.clone(), format!("{v} (new)")));
    }
    ui.add(
        Combobox::new(salt, value)
            .placeholder("Search categories, or type a new one")
            .highlight_matches(true)
            .width(width)
            .items(items)
            .cleanable(true)
            // A name that differs only in capitals is the category that exists.
            .create(|t| {
                let t = t.trim();
                cats.iter()
                    .find(|c| c.eq_ignore_ascii_case(t))
                    .cloned()
                    .unwrap_or_else(|| t.to_owned())
            }),
    );
    if value.as_deref() == Some("") {
        *value = None;
    }
}

/// A multi-select over the existing tags that also takes new names. Nothing is saved here: the
/// rule makes the tags when it is saved.
fn tag_picker(
    ui: &mut egui::Ui,
    salt: impl egui::AsIdSalt,
    tags: &mut Vec<String>,
    data: &Data,
    width: f32,
) {
    let mut items: Vec<(String, String)> = data
        .tags
        .iter()
        .map(|(t, _)| (t.clone(), t.clone()))
        .collect();
    let missing: Vec<String> = tags
        .iter()
        .filter(|t| !items.iter().any(|i| &i.0 == *t))
        .cloned()
        .collect();
    items.extend(missing.into_iter().map(|t| (t.clone(), t)));
    ui.add(
        Combobox::multiple(salt, tags)
            .placeholder("Search tags, or type a new one")
            .highlight_matches(true)
            .width(width)
            .items(items)
            .create(|t| bahi_core::tags::normalize(t).unwrap_or_default()),
    );
    tags.retain(|t| !t.is_empty());
}

/// A color row for each tag of the flow that does not exist yet.
fn new_tag_colors(
    ui: &mut egui::Ui,
    steps: &[Step],
    colors: &mut HashMap<String, String>,
    data: &Data,
) {
    let tags = rules::gives(steps).tags;
    colors.retain(|t, _| tags.contains(t));
    for t in tags
        .iter()
        .filter(|t| !data.tags.iter().any(|(x, _)| x == *t))
    {
        let used: Vec<String> = data
            .tag_colors
            .values()
            .chain(colors.values())
            .cloned()
            .collect();
        let hex = colors
            .entry(t.clone())
            .or_insert_with(|| bahi_core::tags::suggest_color(&used).to_string());
        color_row(ui, t, hex);
    }
}

/// The color choice for a new tag: the 12 presets and a picker.
fn color_row(ui: &mut egui::Ui, tag: &str, hex: &mut String) {
    ui.horizontal_wrapped(|ui| {
        // Tight, so one tag takes one line.
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().button_padding.x = 0.0;
        ui.add_sized(
            [90.0, 20.0],
            egui::Label::new(theme::muted(tag).size(12.0)).truncate(),
        );
        for (name, preset) in bahi_core::tags::COLORS {
            let (r, g, b) = bahi_core::tags::parse_color(preset).unwrap_or((0, 0, 0));
            let chosen = hex.eq_ignore_ascii_case(preset);
            let btn = egui::Button::new(if chosen { "\u{2713}" } else { "" })
                .fill(Color32::from_rgb(r, g, b))
                .min_size(egui::vec2(19.0, 19.0));
            if ui.add(btn).on_hover_text(name).clicked() {
                *hex = preset.to_string();
            }
        }
        let (r, g, b) = bahi_core::tags::parse_color(hex).unwrap_or((0, 0, 0));
        let mut c = Color32::from_rgb(r, g, b);
        if ui.color_edit_button_srgba(&mut c).changed() {
            *hex = bahi_core::tags::hex((c.r(), c.g(), c.b()));
        }
    });
}

/// The colors picked for tags that are new, saved after the tags exist.
fn save_colors(
    store: &bahi_core::store::Store,
    tags: &[String],
    colors: &HashMap<String, String>,
) -> Result<(), String> {
    for t in tags {
        if let Some(hex) = colors.get(t) {
            store.set_tag_color(t, hex)?;
        }
    }
    Ok(())
}

fn pattern_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.patterns.pat_form.open {
        return;
    }
    let mut open = true;
    let mut submit = false;
    let f = &mut app.patterns.pat_form;
    let data = &app.data;
    let editing = f.editing.is_some();
    // Worked out again only when the regexes or the rows change.
    let list = f.list();
    let key = format!("{list:?}|{}", data.version);
    if f.found.as_ref().is_none_or(|(k, _)| *k != key) {
        let mut hits: Vec<usize> = match Probe::new(&list, "") {
            Ok(p) if !list.is_empty() => (0..data.txs.len())
                .filter(|&i| p.matches(&data.txs[i].txn))
                .collect(),
            _ => Vec::new(),
        };
        hits.sort_by_key(|&i| std::cmp::Reverse(data.txs[i].txn.date));
        f.found = Some((key, hits));
    }
    Dialog::new("pattern_dialog")
        .title(if editing { "Edit pattern" } else { "New pattern" })
        .description("A pattern names a merchant. Rows that match any of its regexes belong to it. To give them a category or tags, make a rule for the pattern.")
        .width(520.0)
        .centered()
        .show(ctx, &mut open, |ui| {
            egui::Grid::new("pattern_form")
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    ui.label(theme::muted("Label"));
                    ui.add(fastframe_ui::Input::new(&mut f.label).placeholder("Landlord").width(380.0));
                    ui.end_row();
                    ui.label(theme::muted("Regexes"));
                    theme::mono_multiline(ui, &mut f.regexes, "JANESMITH  (one regex on each line)", 380.0, 4);
                    ui.end_row();
                    ui.label(theme::muted("Try it on"));
                    ui.add(fastframe_ui::Input::new(&mut f.sample).placeholder("Paste a narration").width(380.0));
                    ui.end_row();
                });
            let list = f.list();
            let bad = list.iter().find_map(|r| core::validate(r).err().map(|e| (r.clone(), e)));
            if let Some((r, e)) = &bad {
                ui.label(
                    RichText::new(format!("\"{r}\" is not a valid regex: {}", e.lines().last().unwrap_or(""))).color(theme::WARN),
                );
            } else if !list.is_empty() && !f.sample.is_empty() {
                let hit = list.iter().any(|r| core::is_match(r, &f.sample));
                ui.label(if hit {
                    RichText::new("A regex matches the sample.").color(theme::CREDIT)
                } else {
                    RichText::new("No regex matches the sample.").color(theme::WARN)
                });
                match data.sorter.merchant(&f.sample) {
                    Some(p) => ui.label(theme::muted(format!("Today the sample belongs to {}.", p.label))),
                    None => ui.label(theme::muted("Today no pattern matches the sample.")),
                };
            }
            ui.label(theme::muted("Regexes see the narration in capitals with the spaces removed, so write JANESMITH, not Jane Smith.").size(12.0));
            if let Some((_, hits)) = &f.found
                && !list.is_empty()
                && bad.is_none()
            {
                found_rows(ui, data, hits, f.label.trim());
            }
            let ready = !f.label.trim().is_empty() && !list.is_empty() && bad.is_none();
            ui.add_space(6.0);
            if ui
                .add_enabled(ready, theme::submit_button(ready, if editing { "Save pattern" } else { "Add pattern" }))
                .clicked()
            {
                submit = true;
            }
        });
    if submit {
        let f = &app.patterns.pat_form;
        let list = f.list();
        let saved = match f.editing {
            Some(id) => app.store.update_pattern(id, &f.label, &list),
            None => app.store.add_pattern(&f.label, &list).map(|_| ()),
        };
        match saved {
            Ok(()) => {
                app.patterns.pat_form = PatForm::default();
                app.reload();
            }
            Err(e) => app.error = Some(e),
        }
    } else if !open {
        app.patterns.pat_form.open = false;
    }
}

/// The rows a pattern matches. A row that has another merchant now says which.
fn found_rows(ui: &mut egui::Ui, data: &Data, hits: &[usize], label: &str) {
    ui.label(format!(
        "Matches {} {}.",
        hits.len(),
        if hits.len() == 1 { "row" } else { "rows" }
    ));
    egui::ScrollArea::vertical()
        .id_salt("pattern_hits")
        .max_height(110.0)
        .show_rows(ui, 20.0, hits.len(), |ui, range| {
            for &i in &hits[range] {
                let t = &data.txs[i];
                ui.horizontal(|ui| {
                    ui.set_height(20.0);
                    ui.label(
                        theme::num(
                            t.txn.date.format("%d %b %y").to_string(),
                            Some(theme::MUTED),
                        )
                        .size(12.0),
                    );
                    ui.label(
                        RichText::new(clip(&t.txn.narration, 34))
                            .monospace()
                            .size(12.0),
                    )
                    .on_hover_text(&t.txn.narration);
                    let color = (t.txn.amount > 0).then_some(theme::CREDIT);
                    ui.label(theme::num(theme::inr(t.txn.amount, true), color).size(12.0));
                    if let Some(m) = t.merchant.as_ref().filter(|m| *m != label) {
                        ui.label(theme::muted(format!("now {m}")).size(11.0));
                    }
                });
            }
        });
}

/// What a flow box needs to draw itself.
struct FlowUi<'a> {
    data: &'a Data,
    cats: &'a [String],
}

/// A short line from one box to the next.
fn link(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 10.0), egui::Sense::hover());
    ui.painter().vline(
        rect.left() + 20.0,
        rect.y_range(),
        egui::Stroke::new(2.0, theme::ACTIVE),
    );
}

fn box_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::SUNK)
        .stroke(egui::Stroke::new(1.0, theme::ACTIVE))
        .corner_radius(8.0)
        .inner_margin(8.0)
}

fn count(n: usize) -> RichText {
    theme::muted(format!("{n} {}", if n == 1 { "row" } else { "rows" })).size(12.0)
}

fn remove_button(ui: &mut egui::Ui) -> bool {
    ui.add(fastframe_ui::Button::new("Remove").small())
        .on_hover_text("Remove this box")
        .clicked()
}

/// The boxes of one flow, top to bottom, with the buttons that add one. `rows` are the rows
/// that reach the flow.
fn flow(ui: &mut egui::Ui, x: &FlowUi, steps: &mut Vec<Step>, rows: &[&bahi_core::Txn]) {
    let mut remove = None;
    let mut wrap = None;
    for (i, step) in steps.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            if i > 0 {
                link(ui);
            }
            match step {
                Step::Add { category, tags } => {
                    box_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Add").strong());
                            ui.label(count(rows.len()));
                            if ui
                                .add(fastframe_ui::Button::new("Only if").small())
                                .on_hover_text("Put a condition in front of this box")
                                .clicked()
                            {
                                wrap = Some(i);
                            }
                            if remove_button(ui) {
                                remove = Some(i);
                            }
                        });
                        let width = (ui.available_width() - 80.0).min(380.0);
                        ui.horizontal(|ui| {
                            ui.add_sized([70.0, 20.0], egui::Label::new(theme::muted("Category")));
                            let mut value = (!category.is_empty()).then(|| category.clone());
                            category_picker(ui, "box_cat", &mut value, x.cats, width);
                            *category = value.unwrap_or_default();
                        });
                        ui.horizontal(|ui| {
                            ui.add_sized([70.0, 20.0], egui::Label::new(theme::muted("Tags")));
                            tag_picker(ui, "box_tags", tags, x.data, width);
                        });
                    });
                }
                Step::If { when, yes, no } => {
                    let filter = RuleFilter::parse(when);
                    let mut split: (Vec<&bahi_core::Txn>, Vec<&bahi_core::Txn>) =
                        Default::default();
                    if let Ok(f) = &filter
                        && !when.trim().is_empty()
                    {
                        split = rows.iter().copied().partition(|t| f.matches(t));
                    }
                    box_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("If").strong());
                            let width = (ui.available_width() - 150.0).min(330.0);
                            theme::mono_input(ui, when, "-amt:>500 -type:debit", width);
                            ui.menu_button("Filters", |ui| {
                                for (name, hint) in RULE_PARAMS {
                                    if ui.button(format!("-{name}:  {hint}")).clicked() {
                                        if !when.is_empty() && !when.ends_with(' ') {
                                            when.push(' ');
                                        }
                                        when.push_str(&format!("-{name}:"));
                                        ui.close();
                                    }
                                }
                            });
                            if remove_button(ui) {
                                remove = Some(i);
                            }
                        });
                    });
                    for (name, id, list, rows) in
                        [("Yes", "yes", yes, &split.0), ("No", "no", no, &split.1)]
                    {
                        ui.indent(id, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(name).strong().size(13.0));
                                ui.label(count(rows.len()));
                            });
                            flow(ui, x, list, rows);
                        });
                    }
                }
            }
        });
    }
    if let Some(i) = remove {
        steps.remove(i);
    }
    if let Some(i) = wrap {
        let inner = steps.remove(i);
        steps.insert(
            i,
            Step::If {
                when: String::new(),
                yes: vec![inner],
                no: vec![],
            },
        );
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui
            .add(fastframe_ui::Button::new("+ Add box").small())
            .on_hover_text("Give a category or tags")
            .clicked()
        {
            steps.extend(Step::simple("", "", &[]));
        }
        if ui
            .add(fastframe_ui::Button::new("+ If box").small())
            .on_hover_text("Branch on a condition")
            .clicked()
        {
            steps.push(Step::If {
                when: String::new(),
                yes: Step::simple("", "", &[]),
                no: vec![],
            });
        }
    });
}

/// Why the flow cannot be saved: a condition that is missing or cannot be read.
fn flow_problem(steps: &[Step]) -> Option<String> {
    steps.iter().find_map(|s| match s {
        Step::Add { .. } => None,
        Step::If { when, yes, no } => {
            if when.trim().is_empty() {
                Some("Write the condition of each If box.".to_string())
            } else {
                RuleFilter::parse(when)
                    .err()
                    .or_else(|| flow_problem(yes))
                    .or_else(|| flow_problem(no))
            }
        }
    })
}

fn rule_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.patterns.rule_form.open {
        return;
    }
    let cats = category_names(app);
    let mut patterns: Vec<(i64, String)> = app
        .data
        .patterns
        .iter()
        .map(|p| (p.id, p.label.clone()))
        .collect();
    patterns.sort_by_key(|p| p.1.to_lowercase());
    // The rows of the patterns: found again only when they change.
    {
        let f = &mut app.patterns.rule_form;
        let data = &app.data;
        let key = format!(
            "{:?}|{}|{}|{}",
            f.patterns, f.new_pattern, f.regex, data.version
        );
        if f.matched.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut regexes: Vec<String> = data
                .patterns
                .iter()
                .filter(|p| f.patterns.contains(&p.id))
                .flat_map(|p| p.regexes.clone())
                .collect();
            if f.new_pattern && !f.regex.trim().is_empty() {
                regexes.push(f.regex.clone());
            }
            let hits = match Probe::new(&regexes, "") {
                Ok(p) if !regexes.is_empty() => (0..data.txs.len())
                    .filter(|&i| p.matches(&data.txs[i].txn))
                    .collect(),
                _ => Vec::new(),
            };
            f.matched = Some((key, hits));
        }
    }
    let mut open = true;
    let mut submit = false;
    let f = &mut app.patterns.rule_form;
    let data = &app.data;
    let editing = f.editing.is_some();
    // The flow scrolls, so the rest of the dialog stays in the window.
    let flow_height = (ctx.content_rect().height() - 305.0).max(160.0);
    Dialog::new("rule_dialog")
        .title(if editing { "Edit rule" } else { "New rule" })
        .description("Rows of the patterns go down the boxes. A box can give only tags. Rows you edited by hand are left alone.")
        .width(640.0)
        .centered()
        .show(ctx, &mut open, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized([70.0, 20.0], egui::Label::new(theme::muted("Patterns")));
                ui.add(
                    Combobox::multiple("rule_pattern", &mut f.patterns)
                        .placeholder("Search patterns, pick one or more")
                        .highlight_matches(true)
                        .empty_text("No pattern matches")
                        .width(400.0)
                        .items(patterns.clone()),
                );
                if !f.new_pattern && ui.add(fastframe_ui::Button::new("New pattern").small()).clicked() {
                    f.new_pattern = true;
                }
            });
            if f.new_pattern {
                ui.horizontal(|ui| {
                    ui.add_space(78.0);
                    ui.add(fastframe_ui::Input::new(&mut f.label).placeholder("New pattern label").width(180.0));
                    theme::mono_input(ui, &mut f.regex, "REGEX", 210.0);
                    if ui.add(fastframe_ui::Button::new("Remove").small()).on_hover_text("Do not make a new pattern").clicked() {
                        f.new_pattern = false;
                    }
                });
            }
            let hits: Vec<&crate::data::Tx> = f
                .matched
                .as_ref()
                .map(|(_, h)| h.iter().filter_map(|&i| data.txs.get(i)).collect())
                .unwrap_or_default();
            let rows: Vec<&bahi_core::Txn> = hits.iter().map(|t| &t.txn).collect();
            link(ui);
            egui::ScrollArea::vertical()
                .id_salt("rule_flow")
                // Shown all the time, so a branch below the fold is not missed.
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .max_height(flow_height)
                .min_scrolled_height(flow_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    flow(ui, &FlowUi { data, cats: &cats }, &mut f.steps, &rows);
                    new_tag_colors(ui, &f.steps, &mut f.colors, data);
                });
            ui.add_space(4.0);
            let regex_err = (f.new_pattern && !f.regex.is_empty()).then(|| core::validate(&f.regex)).and_then(Result::err);
            let label_taken = f.new_pattern && data.patterns.iter().any(|p| p.label.eq_ignore_ascii_case(f.label.trim()));
            let problem = regex_err
                .map(|e| format!("Not a valid regex: {}", e.lines().last().unwrap_or("")))
                .or_else(|| label_taken.then(|| format!("The pattern \"{}\" exists already. Pick it from the list.", f.label.trim())))
                .or_else(|| flow_problem(&f.steps));
            // A new pattern that was started must be complete.
            let has_pattern = if f.new_pattern {
                !f.label.trim().is_empty() && !f.regex.trim().is_empty()
            } else {
                !f.patterns.is_empty()
            };
            let mut kept = f.steps.clone();
            rules::prune(&mut kept);
            if let Some(p) = &problem {
                ui.label(RichText::new(p).color(theme::WARN));
            } else if !has_pattern {
                ui.label(theme::muted("Pick a pattern to see the rows it matches."));
            } else {
                let edited = hits.iter().filter(|t| t.edited).count();
                let mut t = format!("Matches {} {} now.", hits.len(), if hits.len() == 1 { "row" } else { "rows" });
                if edited > 0 {
                    t.push_str(&format!(" {edited} edited by hand stay as they are."));
                }
                ui.label(theme::muted(t));
            }
            let ready = has_pattern && !kept.is_empty() && problem.is_none();
            ui.add_space(4.0);
            if ui
                .add_enabled(ready, theme::submit_button(ready, if editing { "Save rule" } else { "Add rule" }))
                .on_disabled_hover_text("Pick a pattern, and give a category or at least one tag")
                .clicked()
            {
                submit = true;
            }
        });
    if submit {
        let f = &app.patterns.rule_form;
        let store = &app.store;
        // One step: the new pattern, categories and tags are made only when the rule is.
        let saved = store.atomic(|| {
            let mut patterns = f.patterns.clone();
            if f.new_pattern {
                patterns.push(store.add_pattern(&f.label, std::slice::from_ref(&f.regex))?);
            }
            match f.editing {
                Some(id) => store.update_rule(id, &patterns, &f.steps)?,
                None => {
                    store.add_rule(&patterns, &f.steps)?;
                }
            }
            save_colors(store, &rules::gives(&f.steps).tags, &f.colors)
        });
        match saved {
            Ok(()) => {
                app.patterns.rule_form = RuleForm::default();
                app.reload();
            }
            Err(e) => app.error = Some(e),
        }
    } else if !open {
        app.patterns.rule_form.open = false;
    }
}

fn category_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.patterns.cat_form.open {
        return;
    }
    let mut open = true;
    let mut submit = false;
    let f = &mut app.patterns.cat_form;
    let renaming = f.old.is_some();
    Dialog::new("category_dialog")
        .title(if renaming {
            "Rename category"
        } else {
            "New category"
        })
        .description("A category can be empty. Rules give it to rows, and you can set it by hand.")
        .width(420.0)
        .centered()
        .show(ctx, &mut open, |ui| {
            ui.add(
                fastframe_ui::Input::new(&mut f.name)
                    .placeholder("Category name")
                    .width(370.0),
            );
            ui.add_space(6.0);
            if ui
                .add_enabled(
                    !f.name.trim().is_empty(),
                    theme::submit_button(
                        !f.name.trim().is_empty(),
                        if renaming { "Rename" } else { "Add category" },
                    ),
                )
                .clicked()
            {
                submit = true;
            }
        });
    if submit {
        let f = &app.patterns.cat_form;
        let result = match &f.old {
            Some(old) => app.store.rename_category(old, &f.name),
            None => app.store.add_category(&f.name),
        };
        match result {
            Ok(()) => {
                app.patterns.selected = Some(f.name.trim().to_string());
                app.patterns.cat_form = CatForm::default();
                app.reload();
            }
            Err(e) => app.error = Some(e),
        }
    } else if !open {
        app.patterns.cat_form.open = false;
    }
}

fn tag_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.patterns.tag_form.open {
        return;
    }
    let items: Vec<(i64, String)> = app
        .data
        .rules
        .iter()
        .map(|r| {
            let g = rules::gives(&r.steps);
            let c = if g.categories.is_empty() {
                "tags only".to_string()
            } else {
                g.categories.join(", ")
            };
            let when = if g.conditions.is_empty() {
                String::new()
            } else {
                format!(", {}", g.conditions.join(", "))
            };
            (
                r.id,
                format!("{} \u{2192} {c}{when}", app.data.rule_label(r)),
            )
        })
        .collect();
    let used: Vec<String> = app.data.tag_colors.values().cloned().collect();
    let mut open = true;
    let mut submit = false;
    let f = &mut app.patterns.tag_form;
    let editing = f.old.is_some();
    Dialog::new("tag_dialog")
        .title(if editing { "Edit tag" } else { "New tag" })
        .description(
            "A tag needs no rule. Pick rules only if you want the tag put on rows by itself.",
        )
        .width(460.0)
        .centered()
        .show(ctx, &mut open, |ui| {
            egui::Grid::new("tag_form")
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    ui.label(theme::muted("Name"));
                    ui.add(
                        fastframe_ui::Input::new(&mut f.name)
                            .placeholder("team lunch")
                            .width(310.0),
                    );
                    ui.end_row();
                    ui.label(theme::muted("Rules"));
                    ui.add(
                        Combobox::multiple("tag_form_rules", &mut f.rules)
                            .placeholder("Search rules (optional, for auto-tagging)")
                            .highlight_matches(true)
                            .empty_text("No rule matches")
                            .width(310.0)
                            .items(items.clone()),
                    );
                    ui.end_row();
                });
            let hex = f
                .color
                .get_or_insert_with(|| bahi_core::tags::suggest_color(&used).to_string());
            if bahi_core::tags::normalize(&f.name).is_some() {
                color_row(ui, f.name.trim(), hex);
            }
            ui.add_space(6.0);
            let ok = bahi_core::tags::normalize(&f.name).is_some();
            if ui
                .add_enabled(
                    ok,
                    theme::submit_button(ok, if editing { "Save tag" } else { "Add tag" }),
                )
                .clicked()
            {
                submit = true;
            }
        });
    if submit {
        let f = &app.patterns.tag_form;
        let store = &app.store;
        let result = (|| {
            let name = match &f.old {
                Some(old) => {
                    store.rename_tag(old, &f.name)?;
                    bahi_core::tags::normalize(&f.name).unwrap_or_default()
                }
                None => store.create_tag(&f.name, None)?,
            };
            store.set_tag_rules(&name, &f.rules)?;
            if let Some(hex) = &f.color {
                store.set_tag_color(&name, hex)?;
            }
            Ok::<(), String>(())
        })();
        match result {
            Ok(()) => {
                app.patterns.tag_form = TagForm::default();
                app.reload();
            }
            Err(e) => app.error = Some(e),
        }
    } else if !open {
        app.patterns.tag_form.open = false;
    }
}

/// Groups of one direction, in stack order: skipped ones sit lower, then the biggest first.
fn stack(app: &App) -> Vec<Unmatched> {
    let credit = app.patterns.flow == Flow::Credits;
    let mut list: Vec<Unmatched> = app
        .patterns
        .unmatched
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|u| u.credit == credit)
        .collect();
    // The sort is stable, so groups with the same rank keep their biggest-first order.
    list.sort_by_key(|u| app.patterns.rank.get(&u.key()).copied().unwrap_or(0));
    list
}

/// One group at a time, like a stack of tasks: finish or skip the top one and the next comes up.
fn not_matched(app: &mut App, ui: &mut egui::Ui) {
    let list = stack(app);
    let credit = app.patterns.flow == Flow::Credits;
    if list.is_empty() {
        ui.add_space(24.0);
        ui.label(RichText::new("Nothing left").size(18.0));
        ui.label(theme::muted(format!(
            "Every {} has a pattern.{}",
            if credit { "credit" } else { "debit" },
            if app.patterns.done > 0 {
                format!(" You finished {} this session.", app.patterns.done)
            } else {
                String::new()
            }
        )));
        return;
    }
    ui.label(
        theme::muted(format!(
            "{} left, {} done this session. Biggest first. Name the merchant to finish one, or skip it to the back of the stack.",
            list.len(),
            app.patterns.done
        ))
        .size(12.0),
    );
    ui.add_space(6.0);
    let top = list[0].clone();
    let key = top.key();
    if app
        .patterns
        .rows_cache
        .as_ref()
        .is_none_or(|(k, _)| *k != key)
    {
        let rows: Vec<usize> = app
            .data
            .txs
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t.merchant.is_none()
                    && t.txn.amount != 0
                    && (t.txn.amount > 0) == top.credit
                    && core::suggest(&t.txn.narration) == top.suggestion
            })
            .map(|(i, _)| i)
            .collect();
        app.patterns.rows_cache = Some((key.clone(), rows));
    }
    let wide = ui.available_width() > 1000.0;
    let mut action = None;
    let mut body = |ui: &mut egui::Ui, app: &mut App| {
        ui.vertical(|ui| {
            ui.set_width(if wide {
                560.0
            } else {
                ui.available_width().min(640.0)
            });
            action = top_card(app, ui, &top);
            // The next groups peek out from under the top one.
            for (k, next) in list.iter().skip(1).take(2).enumerate() {
                let shrink = 22.0 * (k as f32 + 1.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 26.0),
                    egui::Sense::hover(),
                );
                let rect = rect.shrink2(egui::vec2(shrink, 0.0));
                let p = ui.painter();
                p.rect_filled(
                    rect,
                    8.0,
                    theme::RAISED.gamma_multiply(1.0 - 0.25 * k as f32),
                );
                p.text(
                    rect.left_center() + egui::vec2(12.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{}  ({} rows)", clip(&next.sample, 40), next.count),
                    egui::FontId::monospace(11.0),
                    theme::MUTED,
                );
            }
        });
    };
    if wide {
        ui.horizontal_top(|ui| {
            body(ui, app);
            ui.add_space(16.0);
            ui.vertical(|ui| rows_panel(app, ui, &top));
        });
    } else {
        body(ui, app);
        ui.add_space(8.0);
        rows_panel(app, ui, &top);
    }
    apply(app, action);
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "\u{2026}"
    }
}

/// What the top card asked for.
enum Action {
    /// Put the regex on the pattern with this merchant name, or make the pattern.
    Add {
        regex: String,
        merchant: String,
    },
    Edit {
        sample: String,
        regex: String,
        merchant: String,
    },
    Skip,
}

/// A merchant dropdown: the existing patterns, or a new name typed in. Nothing is saved here.
fn merchant_picker(
    ui: &mut egui::Ui,
    salt: impl egui::AsIdSalt,
    value: &mut Option<String>,
    labels: &[String],
    width: f32,
) {
    let mut items: Vec<(String, String)> = labels.iter().map(|c| (c.clone(), c.clone())).collect();
    if let Some(v) = value.as_ref().filter(|v| !labels.contains(v)) {
        items.push((v.clone(), format!("{v} (new)")));
    }
    ui.add(
        Combobox::new(salt, value)
            .placeholder("Pick a merchant, or type a new name")
            .highlight_matches(true)
            .width(width)
            .items(items)
            .create(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")),
    );
    if value.as_deref() == Some("") {
        *value = None;
    }
}

fn top_card(app: &mut App, ui: &mut egui::Ui, u: &Unmatched) -> Option<Action> {
    let key = u.key();
    let labels: Vec<String> = {
        let mut v: Vec<String> = app.data.patterns.iter().map(|p| p.label.clone()).collect();
        v.sort_by_key(|l| l.to_lowercase());
        v
    };
    let guess = core::guess_merchant(&u.sample);
    let merchant = app.patterns.prompts.entry(key).or_insert_with(|| {
        (!guess.is_empty()).then(|| {
            // A guess that names an existing pattern uses its exact spelling.
            labels
                .iter()
                .find(|l| l.eq_ignore_ascii_case(&guess))
                .cloned()
                .unwrap_or(guess.clone())
        })
    });
    let mut action = None;
    theme::card(ui, |ui| {
        let w = ui.available_width();
        ui.add(egui::Label::new(
            RichText::new(&u.sample).monospace().size(13.0),
        ));
        ui.label(
            theme::muted(format!(
                "{} rows, {} {}",
                u.count,
                theme::inr(u.total, false),
                if u.credit { "received" } else { "spent" }
            ))
            .size(12.0),
        );
        ui.add_space(6.0);
        ui.label(theme::muted("Merchant").size(12.0));
        merchant_picker(
            ui,
            ("prompt_merchant", &u.suggestion, u.credit),
            merchant,
            &labels,
            w,
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let name = merchant.clone().unwrap_or_default();
            let exists = labels.iter().any(|l| l.eq_ignore_ascii_case(&name));
            let text = if exists {
                format!("Add to {name}")
            } else {
                "Create pattern".to_string()
            };
            if ui
                .add_enabled(
                    !name.trim().is_empty(),
                    theme::submit_button(!name.trim().is_empty(), &text),
                )
                .on_disabled_hover_text("Pick a merchant or type a name")
                .clicked()
            {
                action = Some(Action::Add {
                    regex: u.suggestion.clone(),
                    merchant: name.trim().to_string(),
                });
            }
            if ui.add(fastframe_ui::Button::new("Edit regex")).clicked() {
                action = Some(Action::Edit {
                    sample: u.sample.clone(),
                    regex: u.suggestion.clone(),
                    merchant: name.clone(),
                });
            }
            if ui.add(fastframe_ui::Button::new("Skip")).clicked() {
                action = Some(Action::Skip);
            }
        });
    });
    action
}

fn apply(app: &mut App, action: Option<Action>) {
    let Some(action) = action else {
        return;
    };
    let key_of = |app: &App| stack(app).first().map(Unmatched::key);
    match action {
        Action::Skip => {
            if let Some(k) = key_of(app) {
                app.patterns.next_rank += 1;
                let r = app.patterns.next_rank;
                app.patterns.rank.insert(k, r);
            }
        }
        Action::Edit {
            sample,
            regex,
            merchant,
        } => {
            app.patterns.pat_form = PatForm {
                open: true,
                editing: None,
                label: merchant,
                regexes: regex,
                sample,
                found: None,
            };
        }
        Action::Add { regex, merchant } => {
            let key = key_of(app);
            let saved = match app.store.find_pattern(&merchant) {
                Ok(Some(id)) => app.store.add_regex(id, &regex),
                Ok(None) => app.store.add_pattern(&merchant, &[regex]).map(|_| ()),
                Err(e) => Err(e.to_string()),
            };
            match saved {
                Ok(()) => {
                    if let Some(k) = key {
                        app.patterns.prompts.remove(&k);
                    }
                    app.patterns.done += 1;
                    app.reload();
                }
                Err(e) => app.error = Some(e),
            }
        }
    }
}

/// Every row of the top group, so the user sees what the pattern would catch.
fn rows_panel(app: &App, ui: &mut egui::Ui, u: &Unmatched) {
    let rows: &[usize] = app.patterns.rows_cache.as_ref().map_or(&[], |(_, r)| r);
    theme::section(ui, &format!("{} rows in this pattern", rows.len()));
    use fastframe_ui::Column;
    let columns = [
        Column::new("date", "Date").width(110.0),
        Column::new("amount", "Amount").width(130.0).text_right(),
        Column::new("balance", "Balance").width(130.0).text_right(),
        Column::new("narration", "Narration").width(260.0).fill(),
    ];
    let data = &app.data;
    theme::table(
        ui,
        "stack_rows",
        &columns,
        rows.len(),
        (ui.available_height() - 8.0).max(160.0),
        |ui, cell| {
            let t = &data.txs[rows[cell.row]];
            match cell.column {
                0 => cell.label(
                    ui,
                    theme::num(t.txn.date.format("%d %b %Y").to_string(), None),
                ),
                1 => cell.label(
                    ui,
                    theme::num(
                        theme::inr(t.txn.amount, true),
                        (t.txn.amount > 0).then_some(theme::CREDIT),
                    ),
                ),
                2 => cell.label(
                    ui,
                    theme::num(theme::inr(t.txn.balance, false), Some(theme::MUTED)),
                ),
                _ => {
                    // cell.label cannot be selected; this one can, and the menu copies it whole.
                    let text = &t.txn.narration;
                    let r = ui.add(egui::Label::new(text).truncate().selectable(true));
                    r.context_menu(|ui| {
                        if ui.button("Copy narration").clicked() {
                            ui.ctx().copy_text(text.clone());
                            ui.close();
                        }
                    });
                    r
                }
            };
        },
    );
    let _ = u;
}

/// What the color menu asked for.
enum ColorAction {
    Set(String, String),
    Clear(String),
}

fn apply_color(app: &mut App, action: Option<ColorAction>) {
    match action {
        Some(ColorAction::Set(tag, hex)) => {
            if let Err(e) = app.store.set_tag_color(&tag, &hex) {
                app.error = Some(e);
            }
            app.reload();
        }
        Some(ColorAction::Clear(tag)) => {
            if let Err(e) = app.store.clear_tag_color(&tag) {
                app.error = Some(e.to_string());
            }
            app.reload();
        }
        None => {}
    }
}

fn color_menu(
    app: &mut App,
    ui: &mut egui::Ui,
    tag: &str,
    current: Option<egui::Color32>,
    action: &mut Option<ColorAction>,
) {
    ui.set_min_width(190.0);
    ui.label(theme::muted("Pick a color").size(12.0));
    ui.horizontal_wrapped(|ui| {
        for (name, hex) in bahi_core::tags::COLORS {
            let (r, g, b) = bahi_core::tags::parse_color(hex).unwrap_or((0, 0, 0));
            let c = egui::Color32::from_rgb(r, g, b);
            let chosen = current == Some(c);
            let btn = egui::Button::new(if chosen { "\u{2713}" } else { "" })
                .fill(c)
                .min_size(egui::vec2(24.0, 24.0));
            if ui.add(btn).on_hover_text(name).clicked() {
                *action = Some(ColorAction::Set(tag.to_string(), hex.to_string()));
                ui.close();
            }
        }
    });
    ui.add_space(4.0);
    egui::CollapsingHeader::new("More colors").show(ui, |ui| {
        let entry = &mut app.patterns.pick;
        if entry.as_ref().is_none_or(|(t, _)| t != tag) {
            *entry = Some((tag.to_string(), current.unwrap_or(theme::EMBER)));
        }
        if let Some((_, c)) = entry {
            egui::color_picker::color_picker_color32(ui, c, egui::color_picker::Alpha::Opaque);
            if ui
                .add(fastframe_ui::Button::new("Use this color"))
                .clicked()
            {
                let hex = bahi_core::tags::hex((c.r(), c.g(), c.b()));
                *action = Some(ColorAction::Set(tag.to_string(), hex));
                ui.close();
            }
        }
    });
    if current.is_some() && ui.add(fastframe_ui::Button::new("Remove color")).clicked() {
        *action = Some(ColorAction::Clear(tag.to_string()));
        ui.close();
    }
}

#[cfg(test)]
mod ui_tests;
