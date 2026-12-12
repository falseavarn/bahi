//! Categories, patterns and tags, with create, edit and delete for each, and a stack of the rows no pattern matches yet.
//! A pattern has one category (or none) and adds any number of tags. A category has many patterns. A tag needs no pattern.
//! Your patterns run before the built-in ones.

use crate::{App, data::Data, theme};
use bahi_core::patterns::{self as core, Pattern};
use eframe::egui::{self, Color32, RichText};
use fastframe_ui::{Combobox, Dialog};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Categories,
    Patterns,
    Tags,
    Unclassified,
}

/// A delete waiting for the user's answer.
enum Pending {
    Pattern { id: i64, label: String },
    Category { name: String, patterns: usize },
    Tag { name: String },
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Flow {
    #[default]
    Debits,
    Credits,
}

/// The pattern dialog: new, or edit when `editing` is set.
#[derive(Default)]
struct Form {
    open: bool,
    editing: Option<i64>,
    merchant: String,
    regex: String,
    /// A narration to try the rule on.
    sample: String,
    category: Option<String>,
    tags: Vec<String>,
    /// Colors picked for tags that do not exist yet ("#RRGGBB").
    colors: HashMap<String, String>,
}

fn scope_now(s: &State) -> String {
    format!(
        "{}|{:?}|{}|{}|{}",
        s.tab as u8, s.selected, s.filter, s.pattern_filter, s.tag_filter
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
    /// Pattern ids to attach to a new category.
    patterns: Vec<i64>,
}

/// The tag dialog: new, or edit when `old` is set. `patterns` are pattern ids.
#[derive(Default)]
struct TagForm {
    open: bool,
    old: Option<String>,
    name: String,
    color: Option<String>,
    patterns: Vec<i64>,
}

#[derive(Default)]
pub struct State {
    tab: Tab,
    flow: Flow,
    form: Form,
    /// Groups of rows no rule matches. Built on demand, cleared when data changes.
    pub unmatched: Option<Vec<Unmatched>>,
    /// The answer being typed for each group, by `Unmatched::key`.
    prompts: HashMap<String, Prompt>,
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
    tag_filter: String,
    nav: Nav,
    /// Pattern picked in the attach box of the open category. Applied at once.
    attach: Option<i64>,
    dev_row: Option<usize>,
    cat_form: CatForm,
    tag_form: TagForm,
    /// Text of the last "restore built-in patterns" answer.
    note: Option<String>,
    confirm: Option<Pending>,
    /// The color being tried in the picker, and the tag it is for.
    pick: Option<(String, Color32)>,
}

#[derive(Default)]
struct Prompt {
    merchant: Option<String>,
    category: Option<String>,
    tags: Vec<String>,
    colors: HashMap<String, String>,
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
        self.form.open || self.cat_form.open || self.tag_form.open || self.confirm.is_some()
    }

    /// Open the dialog from a row. The regex is a guess for the user to edit.
    pub fn start_from(&mut self, narration: &str, merchant: Option<&str>) {
        self.form = Form {
            open: true,
            sample: narration.to_string(),
            regex: core::suggest(narration),
            merchant: merchant.map(str::to_string).unwrap_or_default(),
            ..Default::default()
        };
    }

    /// Open the dialog for several rows. The regex is each row's guess, joined with `|`, for the user to edit.
    pub fn start_from_many(&mut self, narrations: &[&str]) {
        let Some(first) = narrations.first() else {
            return;
        };
        let mut parts: Vec<String> = narrations.iter().map(|n| core::suggest(n)).collect();
        parts.sort();
        parts.dedup();
        self.form = Form {
            open: true,
            sample: first.to_string(),
            regex: if parts.len() == 1 {
                parts.remove(0)
            } else {
                format!("(?:{})", parts.join("|"))
            },
            merchant: core::guess_merchant(first),
            ..Default::default()
        };
    }

    /// Dev only: `BAHI_TAB=1..4` picks the tab, `BAHI_NEWPAT=1` opens the New pattern dialog.
    pub fn dev_hooks(&mut self) {
        match std::env::var("BAHI_TAB").ok().as_deref() {
            Some("2") => self.tab = Tab::Patterns,
            Some("3") => self.tab = Tab::Tags,
            Some("4") => self.tab = Tab::Unclassified,
            _ => {}
        }
        self.dev_row = std::env::var("BAHI_ROW").ok().and_then(|v| v.parse().ok());
        match std::env::var("BAHI_NEWPAT").ok().as_deref() {
            Some("cat") => self.cat_form.open = true,
            Some("tag") => self.tag_form.open = true,
            Some(_) => self.form.open = true,
            None => {}
        }
    }
}

fn unmatched(app: &App) -> Vec<Unmatched> {
    let mut m: HashMap<String, Unmatched> = HashMap::new();
    for t in app
        .data
        .txs
        .iter()
        .filter(|t| t.category.is_none() && t.txn.amount != 0)
    {
        let suggestion = core::suggest(&t.txn.narration);
        let credit = t.txn.amount > 0;
        let u = Unmatched {
            suggestion,
            sample: t.txn.narration.clone(),
            credit,
            count: 0,
            total: 0,
        };
        let e = m.entry(u.key()).or_insert(u);
        e.count += 1;
        e.total += t.txn.amount.abs();
    }
    // A pattern with no category still finishes a group: the pattern exists, the category comes later.
    let loose: Vec<&Pattern> = app
        .data
        .patterns
        .iter()
        .filter(|p| p.category.is_empty())
        .collect();
    let mut v: Vec<Unmatched> = m
        .into_values()
        .filter(|u| !loose.iter().any(|p| core::is_match(&p.regex, &u.sample)))
        .collect();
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
    let unclassified = format!("Unclassified ({})", debit_groups + credit_groups);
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
                (Tab::Tags, "Tags"),
                (Tab::Unclassified, &unclassified),
            ],
        );
        if app.patterns.tab == Tab::Unclassified {
            ui.add_space(12.0);
            theme::choice(
                ui,
                &mut app.patterns.flow,
                &[(Flow::Debits, &debits), (Flow::Credits, &credits)],
            );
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
        && app.patterns.selected.is_some()
        && let Some(n) = app.patterns.dev_row.take()
    {
        app.patterns.nav.cursor = Some(n);
    }
    egui::ScrollArea::vertical()
        .id_salt("categories_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| match app.patterns.tab {
            Tab::Categories => categories_view(app, ui),
            Tab::Patterns => patterns_view(app, ui),
            Tab::Tags => tags_view(app, ui),
            Tab::Unclassified => not_matched(app, ui),
        });
    let ctx = ui.ctx().clone();
    pattern_dialog(app, &ctx);
    category_dialog(app, &ctx);
    tag_dialog(app, &ctx);
    confirm_dialog(app, &ctx);
}

/// Ask before any delete. The delete runs only when the user confirms.
fn confirm_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(pending) = &app.patterns.confirm else {
        return;
    };
    let (title, text) = match pending {
        Pending::Pattern { label, .. } => (
            "Delete this pattern?",
            format!(
                "\"{label}\" stops matching rows and stops adding tags. Its rows go to the next pattern that matches, or to Unclassified."
            ),
        ),
        Pending::Category { name, patterns } => (
            "Delete this category?",
            format!(
                "\"{name}\" and its {patterns} patterns go. Rows they matched go to the next pattern that matches, or to Unclassified."
            ),
        ),
        Pending::Tag { name } => (
            "Delete this tag?",
            format!(
                "\"{name}\" leaves every row, every pattern and the color list. This includes tags you added by hand."
            ),
        ),
    };
    let mut open = true;
    let answer = fastframe_ui::AlertDialog::new("confirm_delete")
        .title(title)
        .description(text)
        .confirm()
        .ok_text("Delete")
        .destructive()
        .show(ctx, &mut open);
    if answer.action.is_none() && open {
        return;
    }
    let ok = answer.action == Some(fastframe_ui::AlertDialogAction::Ok);
    let pending = app.patterns.confirm.take();
    if !ok {
        return;
    }
    let result = match pending {
        Some(Pending::Pattern { id, .. }) => {
            app.store.delete_pattern(id).map_err(|e| e.to_string())
        }
        Some(Pending::Category { name, .. }) => app
            .store
            .delete_category(&name)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        Some(Pending::Tag { name }) => app.store.delete_tag(&name).map_err(|e| e.to_string()),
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

/// Open the pattern dialog filled from a stored pattern.
fn edit_form(app: &App, p: &Pattern) -> Form {
    Form {
        open: true,
        editing: Some(p.id),
        merchant: p.merchant.clone(),
        regex: p.regex.clone(),
        category: (!p.category.is_empty()).then(|| p.category.clone()),
        tags: app
            .data
            .pattern_tags
            .get(&p.id)
            .cloned()
            .unwrap_or_default(),
        ..Default::default()
    }
}

/// Master and detail: the category list on the left, the patterns of the chosen category on the right.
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
    let s = &mut app.patterns;
    if s.selected
        .as_ref()
        .is_none_or(|c| !cats.iter().any(|x| &x.0 == c))
    {
        s.selected = cats.first().map(|c| c.0.clone());
    }
    let selected = s.selected.clone().unwrap_or_default();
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
            for (name, n) in cats.iter().filter(|c| c.0.to_lowercase().contains(&f)) {
                if category_row(ui, name, *n, *name == selected) {
                    pick = Some(name.clone());
                }
            }
        });
        ui.vertical(|ui| {
            let n = cats.iter().find(|c| c.0 == selected).map_or(0, |c| c.1);
            category_detail(app, ui, &selected, n, &mut act);
        });
    });
    if pick.is_some() {
        app.patterns.selected = pick;
    }
    let tags_only = app
        .data
        .patterns
        .iter()
        .filter(|p| p.category.is_empty())
        .count();
    if tags_only > 0 {
        ui.add_space(8.0);
        ui.label(
            theme::muted(format!(
                "{tags_only} patterns are in no category. Attach them above, or manage them on the Patterns tab."
            ))
            .size(12.0),
        );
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
    } else {
        theme::MUTED.gamma_multiply(1.4)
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

/// The chosen category: its title and actions, then one quiet row for each pattern.
fn category_detail(app: &mut App, ui: &mut egui::Ui, cat: &str, n: usize, act: &mut Option<Act>) {
    // Patterns that are not in this category yet. Picking one attaches it at once.
    let mut items: Vec<(i64, String)> = app
        .data
        .patterns
        .iter()
        .filter(|p| p.category != cat)
        .map(|p| {
            let from = if p.category.is_empty() {
                "no category"
            } else {
                &p.category
            };
            (p.id, format!("{} ({from})", p.merchant))
        })
        .collect();
    items.sort_by_key(|i| i.1.to_lowercase());
    ui.horizontal(|ui| {
        ui.label(RichText::new(cat).size(22.0).strong());
        ui.label(theme::muted(format!(
            "{n} {}",
            if n == 1 { "pattern" } else { "patterns" }
        )));
        ui.add_space(8.0);
        ui.add(
            Combobox::new("attach_pattern", &mut app.patterns.attach)
                .placeholder("Search patterns to attach")
                .highlight_matches(true)
                .empty_text("No pattern matches")
                .width(260.0)
                .items(items),
        );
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
    if let Some(id) = app.patterns.attach.take() {
        *act = Some(Act::Attach(id, cat.to_string()));
    }
    ui.label(theme::muted("Up and Down pick a row, Delete detaches it. Create and edit patterns on the Patterns tab.").size(12.0));
    ui.add_space(6.0);
    let rows: Vec<Pattern> = app
        .data
        .patterns
        .iter()
        .filter(|p| p.category == cat)
        .cloned()
        .collect();
    if rows.is_empty() {
        ui.add_space(16.0);
        ui.label(theme::muted(
            "Empty. Use Attach a pattern above to put patterns in this category.",
        ));
        return;
    }
    // Quiet header, so each column has a name once instead of once per row.
    pattern_header(ui, false);
    let mut nav = std::mem::take(&mut app.patterns.nav);
    let enabled = !ui.ctx().egui_wants_keyboard_input() && !app.patterns.busy();
    let key = nav_keys(ui, &mut nav, rows.len(), enabled);
    for (i, p) in rows.iter().enumerate() {
        pattern_row(ui, p, &app.data, Mode::InCategory, act, &mut nav, i);
    }
    nav.moved = false;
    app.patterns.nav = nav;
    if let Some((true, i)) = key {
        *act = Some(Act::Detach(rows[i].clone()));
    }
}

/// Shown above each list that the keyboard can drive.
const KEY_HINT: &str = "Create, edit and delete patterns here. Up and Down pick a row, E edits it, Delete removes it, Esc lets go.";
const PAT_LABEL: f32 = 210.0;
const PAT_CAT: f32 = 140.0;
const PAT_TAGS: f32 = 200.0;
const PAT_ACTIONS: f32 = 110.0;

/// Where a pattern row is shown: the Patterns tab manages patterns, a category pane only attaches and detaches them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    All,
    InCategory,
}

/// The column rects of a pattern row: label, category (zero wide when `cat` is false), regex, tags, actions.
fn pattern_cols(rect: egui::Rect, cat: bool) -> [egui::Rect; 5] {
    let (x0, x1) = (rect.min.x + 10.0, rect.max.x - 10.0);
    let cat_w = if cat { PAT_CAT + 8.0 } else { 0.0 };
    let regex_w = (x1 - x0 - PAT_LABEL - cat_w - PAT_TAGS - PAT_ACTIONS - 24.0).max(80.0);
    let col = |x: f32, w: f32| {
        egui::Rect::from_min_size(egui::pos2(x, rect.min.y), egui::vec2(w, rect.height()))
    };
    let cat_x = x0 + PAT_LABEL + 8.0;
    let regex_x = cat_x + cat_w;
    let tags_x = regex_x + regex_w + 8.0;
    [
        col(x0, PAT_LABEL),
        col(cat_x, if cat { PAT_CAT } else { 0.0 }),
        col(regex_x, regex_w),
        col(tags_x, PAT_TAGS),
        col(x1 - PAT_ACTIONS, PAT_ACTIONS),
    ]
}

/// A child Ui that fills one cell, centered vertically.
fn cell(ui: &mut egui::Ui, r: egui::Rect) -> egui::Ui {
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    )
}

fn pattern_header(ui: &mut egui::Ui, cat: bool) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    let [label, category, regex, tags, _] = pattern_cols(rect, cat);
    let mut cols = vec![(label, "Label"), (regex, "Pattern"), (tags, "Adds tags")];
    if cat {
        cols.push((category, "Category"));
    }
    for (r, t) in cols {
        cell(ui, r).label(theme::muted(t).size(12.0));
    }
}

/// A pattern: label, regex, tags. Edit and Delete show while the pointer or the keyboard cursor is on the row.
fn pattern_row(
    ui: &mut egui::Ui,
    p: &Pattern,
    data: &Data,
    mode: Mode,
    act: &mut Option<Act>,
    nav: &mut Nav,
    idx: usize,
) {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let hot = row_hot(ui, nav, idx, rect, resp.clicked());
    let [label, category, regex, tags, actions] = pattern_cols(rect, mode == Mode::All);
    if mode == Mode::All {
        let text = if p.category.is_empty() {
            "No category"
        } else {
            &p.category
        };
        cell(ui, category).add(egui::Label::new(theme::muted(text).size(13.0)).truncate());
    }
    cell(ui, label).add(egui::Label::new(RichText::new(&p.merchant).size(14.0)).truncate());
    cell(ui, regex)
        .add(
            egui::Label::new(
                RichText::new(&p.regex)
                    .monospace()
                    .size(12.0)
                    .color(theme::MUTED),
            )
            .truncate(),
        )
        .on_hover_text(&p.regex);
    let mut t = cell(ui, tags);
    for tag in data.pattern_tags.get(&p.id).into_iter().flatten().take(3) {
        let c = data.tag_color(tag).unwrap_or(theme::MUTED);
        t.label(RichText::new("\u{25CF}").color(c).size(11.0));
        t.label(theme::muted(tag).size(12.0));
        t.add_space(4.0);
    }
    if hot {
        let mut a = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(actions)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if mode == Mode::InCategory {
            if a.add(fastframe_ui::Button::new("Detach").small()).clicked() {
                *act = Some(Act::Detach(p.clone()));
            }
        } else {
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
                *act = Some(Act::Edit(p.clone()));
            }
        }
    }
}

/// What a click on a row or card asked for.
enum Act {
    Edit(Pattern),
    DeletePattern(Pattern),
    Attach(i64, String),
    Detach(Pattern),
    RenameCategory(String),
    DeleteCategory(String, usize),
}

fn do_act(app: &mut App, act: Option<Act>) {
    let Some(act) = act else {
        return;
    };
    match act {
        Act::Edit(p) => app.patterns.form = edit_form(app, &p),
        Act::DeletePattern(p) => {
            app.patterns.confirm = Some(Pending::Pattern {
                id: p.id,
                label: p.merchant,
            })
        }
        Act::Attach(id, cat) => {
            if let Err(e) = app.store.set_pattern_category(id, &cat) {
                app.error = Some(e.to_string());
            }
            app.reload();
        }
        Act::Detach(p) => {
            if let Err(e) = app.store.set_pattern_category(p.id, "") {
                app.error = Some(e.to_string());
            }
            app.reload();
        }
        Act::RenameCategory(c) => {
            app.patterns.cat_form = CatForm {
                open: true,
                name: c.clone(),
                old: Some(c),
                patterns: vec![],
            }
        }
        Act::DeleteCategory(name, patterns) => {
            app.patterns.confirm = Some(Pending::Category { name, patterns })
        }
    }
}

fn patterns_view(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if ui.add(theme::primary_button("New pattern")).clicked() {
            app.patterns.form = Form {
                open: true,
                ..Default::default()
            };
        }
        ui.add(
            fastframe_ui::Input::new(&mut app.patterns.pattern_filter)
                .placeholder("Filter by label, category or regex")
                .width(320.0),
        );
        if ui
            .add(fastframe_ui::Button::new("Restore built-in patterns").small())
            .on_hover_text(
                "Adds back a built-in pattern that you deleted or changed. Your changes stay.",
            )
            .clicked()
        {
            app.patterns.note = Some(match app.store.restore_builtins() {
                Ok(0) => "Every built-in pattern is here already.".to_string(),
                Ok(n) => format!("{n} built-in patterns came back."),
                Err(e) => e.to_string(),
            });
            app.reload();
        }
        if let Some(n) = &app.patterns.note {
            ui.label(theme::muted(n).size(12.0));
        }
    });
    ui.label(theme::muted(KEY_HINT).size(12.0));
    ui.add_space(6.0);
    let f = app.patterns.pattern_filter.to_lowercase();
    let mut rows: Vec<Pattern> = app
        .data
        .patterns
        .iter()
        .filter(|p| {
            f.is_empty()
                || p.merchant.to_lowercase().contains(&f)
                || p.category.to_lowercase().contains(&f)
                || p.regex.to_lowercase().contains(&f)
        })
        .cloned()
        .collect();
    rows.sort_by_key(|p| p.merchant.to_lowercase());
    pattern_header(ui, true);
    let mut act = None;
    let mut nav = std::mem::take(&mut app.patterns.nav);
    let enabled = !ui.ctx().egui_wants_keyboard_input() && !app.patterns.busy();
    let key = nav_keys(ui, &mut nav, rows.len(), enabled);
    for (i, p) in rows.iter().enumerate() {
        pattern_row(ui, p, &app.data, Mode::All, &mut act, &mut nav, i);
    }
    nav.moved = false;
    app.patterns.nav = nav;
    if let Some((del, i)) = key {
        act = Some(if del {
            Act::DeletePattern(rows[i].clone())
        } else {
            Act::Edit(rows[i].clone())
        });
    }
    if rows.is_empty() {
        ui.label(theme::muted("No pattern matches the filter."));
    }
    do_act(app, act);
}

/// A category dropdown that can also create a new category by typing its name. The new category
/// is saved at once. Returns true when it made one, so the caller reloads the lists.
fn category_picker(
    ui: &mut egui::Ui,
    store: &bahi_core::store::Store,
    salt: impl egui::AsIdSalt,
    value: &mut Option<String>,
    cats: &[String],
    width: f32,
) -> bool {
    let mut items: Vec<(String, String)> = cats.iter().map(|c| (c.clone(), c.clone())).collect();
    if let Some(v) = value.as_ref().filter(|v| !cats.contains(v)) {
        items.push((v.clone(), v.clone()));
    }
    ui.add(
        Combobox::new(salt, value)
            .placeholder("Search categories, or type a new one")
            .highlight_matches(true)
            .width(width)
            .items(items)
            .cleanable(true)
            .create(|t| t.trim().to_owned()),
    );
    if value.as_deref() == Some("") {
        *value = None;
    }
    let Some(v) = value.as_ref().filter(|v| !cats.contains(v)) else {
        return false;
    };
    // The category may exist already (a built-in pattern uses it): then add_category refuses, and that is fine.
    match store.add_category(v) {
        Ok(()) => true,
        Err(_) => false,
    }
}

/// A multi-select over the existing tags that can create new ones. Each new tag gets a color row.
fn tag_picker(
    ui: &mut egui::Ui,
    store: &bahi_core::store::Store,
    salt: impl egui::AsIdSalt,
    tags: &mut Vec<String>,
    colors: &mut HashMap<String, String>,
    data: &Data,
    width: f32,
) -> bool {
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
    colors.retain(|t, _| tags.contains(t));
    let mut created = false;
    let shown: Vec<String> = tags
        .iter()
        .filter(|t| colors.contains_key(*t) || !data.tags.iter().any(|(x, _)| x == *t))
        .cloned()
        .collect();
    for t in &shown {
        // A new tag is saved at once, so every list shows it. Its color row stays until the form closes.
        if !data.tags.iter().any(|(x, _)| x == t) && store.create_tag(t, None).is_ok() {
            created = true;
        }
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
    created
}

/// The color choice for a new tag: the 12 presets and a picker.
fn color_row(ui: &mut egui::Ui, tag: &str, hex: &mut String) {
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::muted(format!("Color for \"{tag}\"")).size(12.0));
        for (name, preset) in bahi_core::tags::COLORS {
            let (r, g, b) = bahi_core::tags::parse_color(preset).unwrap_or((0, 0, 0));
            let chosen = hex.eq_ignore_ascii_case(preset);
            let btn = egui::Button::new(if chosen { "\u{2713}" } else { "" })
                .fill(Color32::from_rgb(r, g, b))
                .min_size(egui::vec2(20.0, 20.0));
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

/// Save the tags of a pattern, then the colors picked for new tags. Every tag is checked first.
fn save_tags(
    store: &bahi_core::store::Store,
    id: i64,
    tags: &[String],
    colors: &HashMap<String, String>,
) -> Result<(), String> {
    store.set_pattern_tags(id, tags)?;
    for t in tags {
        if let Some(hex) = colors.get(t) {
            store.set_tag_color(t, hex)?;
        }
    }
    Ok(())
}

fn pattern_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.patterns.form.open {
        return;
    }
    let cats = category_names(app);
    let mut open = true;
    let mut submit = false;
    let mut created = false;
    let f = &mut app.patterns.form;
    let data = &app.data;
    let store = &app.store;
    let editing = f.editing.is_some();
    Dialog::new("pattern_dialog")
        .title(if editing { "Edit pattern" } else { "New pattern" })
        .description("A pattern gives matching rows a merchant label and a category, and adds tags. It also applies to old rows. A category and tags are both optional: attach them later.")
        .width(500.0)
        .centered()
        .show(ctx, &mut open, |ui| {
            egui::Grid::new("pattern_form")
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    ui.label(theme::muted("Label"));
                    ui.add(fastframe_ui::Input::new(&mut f.merchant).placeholder("Landlord").width(340.0));
                    ui.end_row();
                    ui.label(theme::muted("Regex"));
                    theme::mono_input(ui, &mut f.regex, "JANESMITH", 340.0);
                    ui.end_row();
                    ui.label(theme::muted("Try it on"));
                    ui.add(fastframe_ui::Input::new(&mut f.sample).placeholder("Paste a narration").width(340.0));
                    ui.end_row();
                    ui.label(theme::muted("Category"));
                    created |= category_picker(ui, store, "form_cat", &mut f.category, &cats, 340.0);
                    ui.end_row();
                    ui.label(theme::muted("Tags"));
                    ui.vertical(|ui| created |= tag_picker(ui, store, "form_tags", &mut f.tags, &mut f.colors, data, 340.0));
                    ui.end_row();
                });
            let check = (!f.regex.is_empty()).then(|| core::validate(&f.regex));
            match &check {
                Some(Err(e)) => {
                    ui.label(
                        RichText::new(format!("Not a valid regex: {}", e.lines().last().unwrap_or("")))
                            .color(theme::WARN),
                    );
                }
                Some(Ok(())) if !f.sample.is_empty() => {
                    ui.label(if core::is_match(&f.regex, &f.sample) {
                        RichText::new("This pattern matches the sample.").color(theme::CREDIT)
                    } else {
                        RichText::new("This pattern does not match the sample.").color(theme::WARN)
                    });
                    match data.categorizer.categorize(&f.sample) {
                        Some(p) => ui.label(theme::muted(format!("Today the sample is {} ({}).", p.merchant, p.category))),
                        None => ui.label(theme::muted("Today no pattern matches the sample.")),
                    };
                }
                _ => {}
            }
            ui.label(theme::muted("Patterns see the narration in capitals with the spaces removed, so write JANESMITH, not Jane Smith.").size(12.0));
            let ready = !f.merchant.trim().is_empty() && matches!(check, Some(Ok(())));
            ui.add_space(6.0);
            if ui
                .add_enabled(ready, theme::primary_button(if editing { "Save pattern" } else { "Add pattern" }))
                .clicked()
            {
                submit = true;
            }
        });
    if created {
        app.reload();
    }
    if submit {
        let f = &app.patterns.form;
        let category = f.category.clone().unwrap_or_default();
        let saved = match f.editing {
            Some(id) => app
                .store
                .update_pattern(id, f.merchant.trim(), category.trim(), &f.regex)
                .map(|_| id),
            None => app
                .store
                .add_pattern(f.merchant.trim(), category.trim(), &f.regex),
        };
        match saved {
            Ok(id) => {
                if let Err(e) = save_tags(&app.store, id, &f.tags, &f.colors) {
                    app.error = Some(e);
                }
                app.patterns.form = Form::default();
                app.reload();
            }
            Err(e) => app.error = Some(format!("{e:?}")),
        }
    } else if !open {
        app.patterns.form.open = false;
    }
}

fn category_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.patterns.cat_form.open {
        return;
    }
    let mut items: Vec<(i64, String)> = app
        .data
        .patterns
        .iter()
        .map(|p| {
            let from = if p.category.is_empty() {
                "no category"
            } else {
                &p.category
            };
            (p.id, format!("{} ({from})", p.merchant))
        })
        .collect();
    items.sort_by_key(|i| i.1.to_lowercase());
    let mut open = true;
    let mut submit = false;
    let f = &mut app.patterns.cat_form;
    let renaming = f.old.is_some();
    Dialog::new("category_dialog")
        .title(if renaming { "Rename category" } else { "New category" })
        .description("A category can be empty. A pattern is in one category, so attaching a pattern here takes it out of its old one.")
        .width(420.0)
        .centered()
        .show(ctx, &mut open, |ui| {
            ui.add(fastframe_ui::Input::new(&mut f.name).placeholder("Category name").width(370.0));
            if !renaming {
                ui.add_space(6.0);
                ui.add(
                    Combobox::multiple("cat_form_patterns", &mut f.patterns)
                        .placeholder("Search patterns to attach (optional)")
                        .highlight_matches(true)
                        .empty_text("No pattern matches")
                        .width(370.0)
                        .items(items),
                );
            }
            ui.add_space(6.0);
            if ui
                .add_enabled(!f.name.trim().is_empty(), theme::primary_button(if renaming { "Rename" } else { "Add category" }))
                .clicked()
            {
                submit = true;
            }
        });
    if submit {
        let f = &app.patterns.cat_form;
        let store = &app.store;
        let result = match &f.old {
            Some(old) => store.rename_category(old, &f.name),
            None => store.add_category(&f.name).and_then(|()| {
                for id in &f.patterns {
                    store
                        .set_pattern_category(*id, &f.name)
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            }),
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
        .patterns
        .iter()
        .map(|p| {
            let c = if p.category.is_empty() {
                "tags only"
            } else {
                &p.category
            };
            (p.id, format!("{} ({c})", p.merchant))
        })
        .collect();
    let used: Vec<String> = app.data.tag_colors.values().cloned().collect();
    let mut open = true;
    let mut submit = false;
    let f = &mut app.patterns.tag_form;
    let editing = f.old.is_some();
    Dialog::new("tag_dialog")
        .title(if editing { "Edit tag" } else { "New tag" })
        .description("A tag needs no pattern. Pick patterns only if you want the tag put on matching rows by itself.")
        .width(460.0)
        .centered()
        .show(ctx, &mut open, |ui| {
            egui::Grid::new("tag_form")
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    ui.label(theme::muted("Name"));
                    ui.add(fastframe_ui::Input::new(&mut f.name).placeholder("team lunch").width(310.0));
                    ui.end_row();
                    ui.label(theme::muted("Patterns"));
                    ui.add(
                        Combobox::multiple("tag_form_patterns", &mut f.patterns)
                            .placeholder("Search patterns (optional, for auto-tagging)")
                            .highlight_matches(true)
                            .empty_text("No pattern matches")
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
                .add_enabled(ok, theme::primary_button(if editing { "Save tag" } else { "Add tag" }))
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
            store.set_tag_patterns(&name, &f.patterns)?;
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
    ui.label(
        theme::muted("A tag goes on rows by hand, or by a pattern that lists it. Click a dot to change its color. Up and Down pick a row, E edits it, Delete removes it.")
            .size(12.0),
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
        let pats = app.store.patterns_of_tag(tag).unwrap_or_default();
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
            pats.len(),
            if pats.len() == 1 {
                "pattern"
            } else {
                "patterns"
            }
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
                patterns: pats,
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
            "{} left, {} done this session. Biggest first. Add a pattern to finish one, or skip it to the back of the stack.",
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
                t.category.is_none()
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
    Add {
        regex: String,
        merchant: String,
        category: String,
        tags: Vec<String>,
        colors: HashMap<String, String>,
    },
    Edit {
        sample: String,
        regex: String,
        merchant: String,
    },
    Skip,
}

fn top_card(app: &mut App, ui: &mut egui::Ui, u: &Unmatched) -> Option<Action> {
    let key = u.key();
    let cats = category_names(app);
    let p = app.patterns.prompts.entry(key.clone()).or_default();
    let mut merchant = p
        .merchant
        .get_or_insert_with(|| core::guess_merchant(&u.sample))
        .clone();
    let mut action = None;
    let mut created = false;
    let store = &app.store;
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
        ui.horizontal(|ui| {
            ui.add(
                fastframe_ui::Input::new(&mut merchant)
                    .placeholder("Label")
                    .width(150.0),
            );
            created |= category_picker(
                ui,
                store,
                ("prompt_cat", &key),
                &mut p.category,
                &cats,
                (w - 160.0).max(120.0),
            );
        });
        created |= tag_picker(
            ui,
            store,
            ("prompt_tags", &key),
            &mut p.tags,
            &mut p.colors,
            &app.data,
            w,
        );
        let category = p.category.clone().unwrap_or_default();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let ready = !merchant.trim().is_empty();
            if ui
                .add_enabled(ready, theme::primary_button("Add pattern"))
                .clicked()
            {
                action = Some(Action::Add {
                    regex: u.suggestion.clone(),
                    merchant: merchant.trim().to_string(),
                    category: category.trim().to_string(),
                    tags: p.tags.clone(),
                    colors: p.colors.clone(),
                });
            }
            if ui.add(fastframe_ui::Button::new("Edit regex")).clicked() {
                action = Some(Action::Edit {
                    sample: u.sample.clone(),
                    regex: u.suggestion.clone(),
                    merchant: merchant.clone(),
                });
            }
            if ui.add(fastframe_ui::Button::new("Skip")).clicked() {
                action = Some(Action::Skip);
            }
        });
    });
    p.merchant = Some(merchant);
    if created {
        app.reload();
    }
    action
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
            app.patterns.form = Form {
                open: true,
                sample,
                regex,
                merchant,
                ..Default::default()
            };
        }
        Action::Add {
            regex,
            merchant,
            category,
            tags,
            colors,
        } => {
            let key = key_of(app);
            match app.store.add_pattern(&merchant, &category, &regex) {
                Ok(id) => {
                    if let Err(e) = save_tags(&app.store, id, &tags, &colors) {
                        app.error = Some(e);
                    }
                    if let Some(k) = key {
                        app.patterns.prompts.remove(&k);
                    }
                    app.patterns.done += 1;
                    app.reload();
                }
                Err(e) => app.error = Some(format!("{e:?}")),
            }
        }
    }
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
