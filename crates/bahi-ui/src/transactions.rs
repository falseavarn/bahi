//! Every row, searchable. Select a row to see its full narration or to make a rule from it.

use crate::{App, Screen, data, theme};
use bahi_core::store::Edit;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use fastframe_ui::{Column, Combobox, Size, Table, TableCell, TableDelegate, TableState};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// How long the table waits after the last inline edit before it saves, so a person can go on to the next cell.
const IDLE_BEFORE_SAVE: Duration = Duration::from_millis(1000);
/// How long "Saved" stays on screen.
const SAVED_SHOWN: Duration = Duration::from_millis(2500);

const SEARCH_HELP: &str = "Plain words search narration, merchant, category and tags.\nA word that starts with - is a filter: -amt:65  -amt:>500  -amt:100..500  -narration:text  -merchant:text  -category:text  -tag:text  -date:2026-11  -type:debit\nValues with spaces go in quotes. Write \\- to search for a dash at the start of a word.";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Dir {
    #[default]
    All,
    Debits,
    Credits,
}

/// The bulk fields. Nothing is saved until the person presses Apply.
#[derive(Default)]
struct Bulk {
    category: Option<String>,
    /// Drop the hand edits of the rows, so the rules set their category and tags again.
    reset: bool,
    add: Vec<String>,
    remove: Vec<String>,
}

impl Bulk {
    fn staged(&self) -> bool {
        self.reset || self.category.is_some() || !self.add.is_empty() || !self.remove.is_empty()
    }
}

#[derive(Default)]
pub struct State {
    query: String,
    category: Option<String>,
    tag: Option<String>,
    dir: Dir,
    /// Edit mode: the Category and Tags cells become fields.
    editing: bool,
    /// Rows ticked for a bulk action, by row id. Only used in Edit mode.
    picked: HashSet<i64>,
    bulk: Bulk,
    /// "Run rules" was pressed once on rows edited by hand, and waits for a second press.
    confirm_run: bool,
    /// A bulk Apply is saving. Its fields clear when the save succeeds.
    bulk_saving: bool,
    /// Inline edits not saved yet: the wanted value of a row's category, and of its hand tags.
    pending_cat: HashMap<i64, Option<String>>,
    pending_tags: HashMap<i64, Vec<String>>,
    /// Inline edits being saved now. The cells keep showing them until the save is back.
    inflight_cat: HashMap<i64, Option<String>>,
    inflight_tags: HashMap<i64, Vec<String>>,
    last_edit: Option<Instant>,
    /// "Save now" was pressed.
    flush_now: bool,
    saved_at: Option<Instant>,
    /// Index into `Data::txs`.
    pub selected: Option<usize>,
    table: TableState,
}

impl State {
    pub fn selected(selected: Option<usize>) -> State {
        State {
            selected,
            ..Default::default()
        }
    }

    /// Dev only: `BAHI_EDIT=n` opens Edit mode with the first n rows ticked. `BAHI_SEARCH=text` fills the search box.
    pub fn dev_hooks(&mut self, first_ids: &[i64]) {
        if let Some(n) = std::env::var("BAHI_EDIT")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
        {
            self.editing = true;
            self.picked.extend(first_ids.iter().take(n));
        }
        if let Ok(q) = std::env::var("BAHI_SEARCH") {
            self.query = q;
        }
    }

    /// Edit mode with these rows ticked, as a person does with the boxes.
    #[cfg(test)]
    pub fn tick_for_test(&mut self, ids: &[i64]) {
        self.editing = true;
        self.picked.extend(ids);
    }

    /// Untick all rows, after a popup saved what they were ticked for.
    pub fn clear_picked(&mut self) {
        self.picked.clear();
    }

    fn waiting(&self) -> usize {
        self.pending_cat.len() + self.pending_tags.len()
    }

    /// A save is back. On failure the cells go back to what is stored.
    pub fn saved(&mut self, ok: bool) {
        self.inflight_cat.clear();
        self.inflight_tags.clear();
        if ok {
            self.saved_at = Some(Instant::now());
            if self.bulk_saving {
                self.bulk = Bulk::default();
            }
        }
        self.bulk_saving = false;
    }
}

/// Called every frame. Saves the inline edits once the person has paused, or at once when they
/// leave Edit mode or this screen.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let s = &app.transactions;
    if app.saving || s.waiting() == 0 {
        return;
    }
    // A menu that is open counts as busy, like the pointer resting on an edited row.
    let busy = egui::Popup::is_any_open(ctx);
    let idle = if busy {
        Duration::ZERO
    } else {
        s.last_edit.map_or(IDLE_BEFORE_SAVE, |t| t.elapsed())
    };
    let leaving = !s.editing || app.screen != Screen::Transactions;
    if !(s.flush_now || leaving || idle >= IDLE_BEFORE_SAVE) {
        ctx.request_repaint_after(IDLE_BEFORE_SAVE - idle);
        return;
    }
    let by_id: HashMap<i64, &data::Tx> = app.data.txs.iter().map(|t| (t.id, t)).collect();
    let mut edits = Vec::new();
    for (&id, want) in &s.pending_cat {
        if by_id.get(&id).is_some_and(|t| &t.category != want) {
            edits.push(Edit::Category(id, want.clone()));
        }
    }
    for (&id, want) in &s.pending_tags {
        let Some(t) = by_id.get(&id) else { continue };
        edits.extend(
            want.iter()
                .filter(|g| !t.tags.contains(g))
                .map(|g| Edit::AddTag(id, g.clone())),
        );
        edits.extend(
            t.tags
                .iter()
                .filter(|g| !want.contains(g))
                .map(|g| Edit::RemoveTag(id, g.clone())),
        );
    }
    let s = &mut app.transactions;
    s.inflight_cat = std::mem::take(&mut s.pending_cat);
    s.inflight_tags = std::mem::take(&mut s.pending_tags);
    s.flush_now = false;
    if edits.is_empty() {
        s.saved(false); // nothing differs: just drop the staged values
        return;
    }
    app.save_edits(edits, "");
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.data.txs.is_empty() {
        ui.add_space(24.0);
        ui.label("No transactions yet.");
        ui.label(theme::muted(
            "Import a statement on the Accounts screen (Ctrl+6).",
        ));
        return;
    }
    let mut cats: Vec<String> = app
        .data
        .txs
        .iter()
        .filter_map(|t| t.category.clone())
        .chain(app.data.categories.iter().map(|c| c.0.clone()))
        .collect();
    cats.sort();
    cats.dedup();
    let s = &mut app.transactions;
    let mut search = None; // (id, has focus) of the search box
    // Row 1: what to look for. Row 2 (below): how the box was understood, and what to type next.
    let full = ui.available_width();
    let mut editing = s.editing;
    egui::Sides::new().height(34.0).show(
        ui,
        |ui| {
            let width = (full - 720.0).clamp(150.0, 440.0);
            let r = ui
                .add(
                    fastframe_ui::Input::new(&mut s.query)
                        .placeholder("Search, or filter: -amt:>500 -narration:swiggy")
                        .width(width),
                )
                .on_hover_text(SEARCH_HELP);
            if r.has_focus() {
                // Tell egui this box wants Tab, or Tab moves the focus away before we see it.
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        r.id,
                        egui::EventFilter {
                            tab: true,
                            ..Default::default()
                        },
                    )
                });
            }
            search = Some((r.id, r.has_focus()));
            let mut all_cats = vec![("Uncategorized".to_string(), "Uncategorized".to_string())];
            all_cats.extend(cats.iter().map(|c| (c.clone(), c.clone())));
            theme::dropdown(
                ui,
                "tx_category",
                &mut s.category,
                "Any category",
                160.0,
                all_cats,
            );
            let tags: Vec<_> = app
                .data
                .tags
                .iter()
                .map(|(t, n)| (t.clone(), format!("{t} ({n})")))
                .collect();
            theme::dropdown(ui, "tx_tag", &mut s.tag, "Any tag", 140.0, tags);
            theme::choice(
                ui,
                &mut s.dir,
                &[
                    (Dir::All, "All"),
                    (Dir::Debits, "Debits"),
                    (Dir::Credits, "Credits"),
                ],
            );
        },
        |ui| {
            // The mode switch sits alone at the right edge: it changes what the whole table does.
            // The segmented control takes the width it is offered, so offer only what it needs.
            ui.allocate_ui_with_layout(
                egui::vec2(126.0, 34.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| theme::choice(ui, &mut editing, &[(false, "View"), (true, "Edit")]),
            );
        },
    );
    s.editing = editing;

    let q = crate::search::parse(&s.query);
    let hints = crate::search::suggest(&s.query, &app.data);
    // Tab takes the first suggestion. The cursor goes to the end, so the next Tab takes the next level.
    if let (Some((id, true)), false) = (search, hints.is_empty())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
    {
        hints[0].apply(&mut s.query);
        let end = egui::text::CCursor::new(s.query.chars().count());
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        egui::TextEdit::store_state(ui.ctx(), id, state);
        ui.memory_mut(|m| m.request_focus(id));
    }
    let shown: Vec<usize> = app
        .data
        .txs
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            app.account.is_none_or(|a| a == t.account_id)
                && match s.dir {
                    Dir::All => true,
                    Dir::Debits => t.txn.amount < 0,
                    Dir::Credits => t.txn.amount > 0,
                }
                && match s.category.as_deref() {
                    None => true,
                    Some("Uncategorized") => t.category.is_none(),
                    Some(c) => t.category.as_deref() == Some(c),
                }
                && s.tag.as_ref().is_none_or(|g| t.all_tags().contains(g))
                && q.matches(t)
        })
        .map(|(i, _)| i)
        .collect();
    let (debits, credits) = shown.iter().fold((0i64, 0i64), |(d, c), &i| {
        let a = app.data.txs[i].txn.amount;
        if a < 0 { (d - a, c) } else { (d, c + a) }
    });
    // One line: how the search was read and what to type next (left), and the totals (right).
    egui::Sides::new().height(26.0).truncate().show(
        ui,
        |ui| {
            for chip in &q.chips {
                if ui
                    .small_button(format!("{}  {}", chip.label, icon::X))
                    .on_hover_text("Remove this filter")
                    .clicked()
                {
                    s.query = chip.remove_from(&s.query);
                }
            }
            for note in &q.notes {
                ui.label(RichText::new(note).color(theme::WARN).size(12.0));
            }
            if !hints.is_empty() {
                ui.label(theme::muted("Next, Tab takes the first:").size(12.0));
                for h in &hints {
                    let b = ui.small_button(&h.label);
                    if b.clicked() {
                        h.apply(&mut s.query);
                    }
                    if !h.hint.is_empty() {
                        b.on_hover_text(&h.hint);
                    }
                }
            }
        },
        |ui| {
            // Right to left, so the last thing added sits at the edge.
            ui.label(RichText::new(theme::inr(credits, false)).monospace());
            ui.label(theme::muted("Credits"));
            ui.label(RichText::new(theme::inr(debits, false)).monospace());
            ui.label(theme::muted("Debits"));
            ui.label(theme::muted(format!("{} rows", shown.len())));
        },
    );
    if app.transactions.editing {
        edit_strip(app, ui);
        bulk_card(app, ui, &shown);
    } else {
        app.transactions.picked.clear();
    }

    let edit = app.transactions.editing;
    let detail_h = if app.transactions.selected.is_some() && !edit {
        120.0
    } else {
        0.0
    };
    let table_h = (ui.available_height() - detail_h - 8.0).max(120.0);
    let mut columns = vec![
        Column::new("date", "Date").width(110.0),
        Column::new("amount", "Amount").width(130.0).text_right(),
        Column::new("balance", "Balance").width(130.0).text_right(),
        Column::new("merchant", "Merchant").width(150.0),
        Column::new("category", "Category").width(if edit { 190.0 } else { 130.0 }),
        Column::new("tags", "Tags").width(if edit { 240.0 } else { 130.0 }),
        Column::new("narration", "Narration").width(300.0).fill(),
    ];
    if edit {
        columns.insert(0, Column::new("pick", "").width(34.0));
    }
    let mut table_state = std::mem::take(&mut app.transactions.table);
    match app.transactions.selected {
        Some(i) => table_state.selection.select(i as u64),
        None => table_state.selection.clear(),
    }
    let mut cat_names: Vec<String> = app.data.categories.iter().map(|c| c.0.clone()).collect();
    for t in &app.data.txs {
        if let Some(c) = &t.category
            && !cat_names.contains(c)
        {
            cat_names.push(c.clone());
        }
    }
    // What the cells show while an edit is waiting or saving: the new value, not the stored one.
    let mut over_cat = app.transactions.inflight_cat.clone();
    over_cat.extend(app.transactions.pending_cat.clone());
    let mut over_tags = app.transactions.inflight_tags.clone();
    over_tags.extend(app.transactions.pending_tags.clone());
    let mut rows = Rows {
        data: &app.data,
        shown: &shown,
        edit,
        cats: cat_names.iter().map(|c| (c.clone(), c.clone())).collect(),
        picked: &app.transactions.picked,
        tag_items: app
            .data
            .tags
            .iter()
            .map(|t| (t.0.clone(), t.0.clone()))
            .collect(),
        open_rows: over_cat.keys().chain(over_tags.keys()).copied().collect(),
        over_cat,
        over_tags,
        changes: Vec::new(),
    };
    let mut table = Table::new(&mut table_state, &columns)
        .id_salt("transactions")
        .size(Size::Small)
        .bordered(false)
        .stripe(true)
        .max_height(table_h);
    if edit {
        table = table.row_height(48.0);
    }
    let resp = table.show(ui, &mut rows);
    let changes = std::mem::take(&mut rows.changes);
    app.transactions.table = table_state;
    for c in changes {
        let s = &mut app.transactions;
        match c {
            Change::Pick(id, on) => {
                if on {
                    s.picked.insert(id);
                } else {
                    s.picked.remove(&id);
                }
            }
            Change::Category(id, v) => {
                s.pending_cat.insert(id, v);
                s.last_edit = Some(Instant::now());
            }
            Change::Tags(id, v) => {
                s.pending_tags.insert(id, v);
                s.last_edit = Some(Instant::now());
            }
            Change::Touch => {
                if s.waiting() > 0 {
                    s.last_edit = Some(Instant::now());
                }
            }
        }
    }
    let clicked = resp.clicked.map(|row| shown[row]);
    // Ctrl or Cmd click ticks the row for a bulk change, as the checkbox does. It keeps the detail pane as it is.
    let ticking = edit && ui.input(|i| i.modifiers.command);
    if let (Some(i), true) = (clicked, ticking) {
        let id = app.data.txs[i].id;
        if !app.transactions.picked.remove(&id) {
            app.transactions.picked.insert(id);
        }
    } else if let Some(i) = clicked {
        app.transactions.selected = if app.transactions.selected == Some(i) {
            None
        } else {
            Some(i)
        };
    }

    // The inspector shows what the table cannot: the full narration, the account and the reference.
    // Edit mode hides it, because tags and categories are edited in the table.
    if let (Some(i), false) = (app.transactions.selected, edit) {
        inspector(app, ui, i);
    }
}

/// View mode, below the table: one row in full. Tags are read-only here. "Edit tags" switches the table to Edit mode.
fn inspector(app: &mut App, ui: &mut egui::Ui, i: usize) {
    let t = &app.data.txs[i];
    let account = app
        .data
        .accounts
        .iter()
        .find(|a| a.account.id == t.account_id)
        .map(|a| data::account_name(&a.account))
        .unwrap_or_default();
    let narration = t.txn.narration.clone();
    let meta = format!(
        "{}  \u{00B7}  {account}  \u{00B7}  reference {}",
        t.txn.date.format("%d %b %Y"),
        if t.txn.reference.is_empty() {
            "none"
        } else {
            &t.txn.reference
        }
    );
    let (tags, edited, id) = (t.tags.clone(), t.edited, t.id);
    let (mut rule, mut edit_tags, mut close, mut reset) = (false, false, false, false);
    ui.add_space(6.0);
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(theme::muted(meta));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui
                    .add(fastframe_ui::Button::new(icon::X))
                    .on_hover_text("Close")
                    .clicked();
                edit_tags = ui
                    .add(fastframe_ui::Button::new("Edit tags"))
                    .on_hover_text("Switch to Edit mode")
                    .clicked();
                rule = ui
                    .add(fastframe_ui::Button::new("Make a rule from this"))
                    .clicked();
                if edited {
                    reset = ui
                        .add(fastframe_ui::Button::new("Let rules decide"))
                        .on_hover_text("Drop the hand edits of this row. The rules then set its category and tags.")
                        .clicked();
                }
            });
        });
        ui.add(egui::Label::new(RichText::new(&narration).monospace()).selectable(true));
        if !tags.is_empty() || edited {
            ui.horizontal_wrapped(|ui| {
                for g in &tags {
                    theme::dot(ui, app.data.tag_color(g));
                    ui.label(theme::muted(g.clone()));
                }
                if edited {
                    ui.label(theme::muted("Edited by hand: rules leave this row alone."));
                }
            });
        }
    });
    if rule {
        app.patterns.start_rule(&app.data, &[id]);
    }
    if reset {
        app.save_edits(vec![Edit::Reset(id)], "Rules ran on the row");
    }
    if edit_tags {
        app.transactions.editing = true;
    }
    if close {
        app.transactions.selected = None;
    }
}

/// The rows of the Transactions table: `shown` holds indices into `Data::txs`.
struct Rows<'a> {
    data: &'a data::Data,
    shown: &'a [usize],
    edit: bool,
    picked: &'a HashSet<i64>,
    /// Edits waiting or saving, by row id: shown instead of the stored value.
    over_cat: HashMap<i64, Option<String>>,
    over_tags: HashMap<i64, Vec<String>>,
    /// Rows with an edit that is waiting or saving.
    open_rows: HashSet<i64>,
    /// Every category, as (value, label) for a combobox.
    cats: Vec<(String, String)>,
    tag_items: Vec<(String, String)>,
    /// What the user changed this frame.
    changes: Vec<Change>,
}

/// One edit made in a cell, by row id.
enum Change {
    Pick(i64, bool),
    /// The category the row should have.
    Category(i64, Option<String>),
    /// The hand tags the row should have.
    Tags(i64, Vec<String>),
    /// The pointer rests on a row with an edit waiting: it is not idle yet.
    Touch,
}

impl TableDelegate for Rows<'_> {
    fn row_count(&self) -> usize {
        self.shown.len()
    }

    fn row_key(&self, row: usize) -> u64 {
        self.shown[row] as u64
    }

    fn cell(&mut self, ui: &mut egui::Ui, cell: &TableCell<'_>) {
        let t = &self.data.txs[self.shown[cell.row]];
        if self.edit
            && self.open_rows.contains(&t.id)
            && ui
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| cell.rect.contains(p))
        {
            self.changes.push(Change::Touch);
        }
        if self.edit && cell.column == 0 {
            let mut on = self.picked.contains(&t.id);
            let before = on;
            ui.add(
                fastframe_ui::Toggle::new(&mut on, "")
                    .style(&fastframe_ui::toggle_styles::Checkbox),
            );
            if on != before {
                self.changes.push(Change::Pick(t.id, on));
            }
            return;
        }
        match cell.column - usize::from(self.edit) {
            0 => {
                cell.label(
                    ui,
                    theme::num(t.txn.date.format("%d %b %Y").to_string(), None),
                );
            }
            1 => {
                let credit = (t.txn.amount > 0).then_some(theme::CREDIT);
                cell.label(ui, theme::num(theme::inr(t.txn.amount, true), credit));
            }
            2 => {
                cell.label(
                    ui,
                    theme::num(theme::inr(t.txn.balance, false), Some(theme::MUTED)),
                );
            }
            3 => {
                cell.label(ui, t.merchant.clone().unwrap_or_default());
            }
            4 if self.edit => {
                let stored = self
                    .over_cat
                    .get(&t.id)
                    .cloned()
                    .unwrap_or_else(|| t.category.clone());
                let mut v = stored.clone();
                ui.add(
                    Combobox::new(("tx_cat", t.id), &mut v)
                        .placeholder("Uncategorized")
                        .highlight_matches(true)
                        .width((cell.rect.width() - 12.0).max(80.0))
                        .items(self.cats.clone())
                        .cleanable(true)
                        .create(|s| s.trim().to_owned()),
                );
                if v.as_deref() == Some("") {
                    v = None;
                }
                if v != stored {
                    self.changes.push(Change::Category(t.id, v));
                }
            }
            4 => {
                match t.category.as_deref() {
                    Some(c) => cell.label(ui, c),
                    None => cell.label(ui, theme::muted("Uncategorized")),
                };
            }
            5 if self.edit => {
                let stored = self
                    .over_tags
                    .get(&t.id)
                    .cloned()
                    .unwrap_or_else(|| t.tags.clone());
                let mut v = stored.clone();
                ui.add(
                    Combobox::multiple(("tx_tags", t.id), &mut v)
                        .placeholder("Add a tag")
                        .highlight_matches(true)
                        .width((cell.rect.width() - 12.0).max(80.0))
                        .items(self.tag_items.clone())
                        .create(|s| bahi_core::tags::normalize(s).unwrap_or_default()),
                );
                v.retain(|g| !g.is_empty());
                if v != stored {
                    self.changes.push(Change::Tags(t.id, v));
                }
            }
            5 => {
                let all = &t.tags;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for g in all {
                        theme::dot(ui, self.data.tag_color(g));
                        ui.label(theme::muted(g.clone()));
                    }
                })
                .response
                .on_hover_text(all.join(", "));
            }
            _ => {
                // cell.label cannot be selected; this one can, and the menu copies it whole.
                let text = &t.txn.narration;
                ui.add(egui::Label::new(text).truncate().selectable(true))
                    .context_menu(|ui| {
                        if ui.button("Copy narration").clicked() {
                            ui.ctx().copy_text(text.clone());
                            ui.close();
                        }
                    });
            }
        }
    }
}

/// Edit mode, first line: says what Edit mode does and where the inline edits stand.
fn edit_strip(app: &mut App, ui: &mut egui::Ui) {
    let waiting = app.transactions.waiting();
    let saving = app.saving && !app.transactions.bulk_saving;
    let recently_saved = app
        .transactions
        .saved_at
        .is_some_and(|t| t.elapsed() < SAVED_SHOWN);
    ui.add_space(4.0);
    let mut flush = false;
    let mut run = false;
    let ids: Vec<i64> = app.transactions.picked.iter().copied().collect();
    let by_hand = app
        .data
        .txs
        .iter()
        .filter(|t| t.edited && app.transactions.picked.contains(&t.id))
        .count();
    let confirm = app.transactions.confirm_run && by_hand > 0;
    let idle = !app.queue.busy();
    egui::Sides::new().height(24.0).show(
        ui,
        |ui| {
            ui.label(
                RichText::new(format!("{}  Editing", icon::PENCIL_SIMPLE)).color(theme::EMBER),
            );
            ui.label(theme::muted("Changes save when you pause."));
        },
        |ui| {
            let n = ids.len();
            let label = match (confirm, n) {
                (true, _) => format!(
                    "Run your rules on {by_hand} edited {}?",
                    if by_hand == 1 { "row" } else { "rows" }
                ),
                (false, 0) => "Run rules".to_string(),
                (false, 1) => "Run rules on 1 row".to_string(),
                (false, n) => format!("Run rules on {n} rows"),
            };
            run = ui
                .add_enabled(idle, fastframe_ui::Button::new(label).small())
                .on_hover_text(if n == 0 {
                    "Sort all rows again. Rows you edited by hand stay as they are."
                } else {
                    "Run the rules on the ticked rows. Rows you edited get only your own rules."
                })
                .clicked();
            if saving {
                ui.label(theme::muted("Saving"));
                ui.add(egui::Spinner::new().size(14.0));
            } else if waiting > 0 {
                if ui.add(fastframe_ui::Button::new("Save now")).clicked() {
                    flush = true;
                }
                let n = if waiting == 1 {
                    "1 change".to_string()
                } else {
                    format!("{waiting} changes")
                };
                ui.label(RichText::new(format!("{n} waiting")).color(theme::WARN));
            } else if recently_saved {
                ui.label(RichText::new(format!("{}  Saved", icon::CHECK)).color(theme::CREDIT));
                ui.ctx().request_repaint_after(SAVED_SHOWN);
            }
        },
    );
    app.transactions.flush_now |= flush;
    if run && by_hand > 0 && !confirm {
        // Your rules can replace a hand edit, so it takes a second press.
        app.transactions.confirm_run = true;
    } else if run {
        app.transactions.confirm_run = false;
        if ids.is_empty() {
            app.change("Running the rules on all rows", |s| {
                s.apply_rules(false)
                    .map(|n| format!("Rules ran. {n} rows changed."))
            });
        } else {
            let said = format!("Rules ran on {} rows", ids.len());
            app.change(
                &format!("Running the rules on {} rows", ids.len()),
                move |s| {
                    let edits: Vec<Edit> = ids.into_iter().map(Edit::Reset).collect();
                    s.apply_edits(&edits).map(|()| said)
                },
            );
        }
    }
}

/// Edit mode, second block: choose rows, stage one change for all of them, then press Apply.
fn bulk_card(app: &mut App, ui: &mut egui::Ui, shown: &[usize]) {
    let n = app.transactions.picked.len();
    if n == 0 {
        app.transactions.confirm_run = false;
    }
    ui.add_space(4.0);
    let mut cats: Vec<String> = app.data.categories.iter().map(|c| c.0.clone()).collect();
    for t in &app.data.txs {
        if let Some(c) = &t.category
            && !cats.contains(c)
        {
            cats.push(c.clone());
        }
    }
    let pairs = |mut v: Vec<String>| -> Vec<(String, String)> {
        v.sort_by_key(|x| x.to_lowercase());
        v.dedup();
        v.into_iter().map(|x| (x.clone(), x)).collect()
    };
    let held: Vec<String> = app
        .data
        .txs
        .iter()
        .filter(|t| app.transactions.picked.contains(&t.id))
        .flat_map(|t| t.tags.clone())
        .collect();
    cats.sort_by_key(|c| c.to_lowercase());
    let busy = app.saving;
    let visible: HashSet<i64> = shown.iter().map(|&i| app.data.txs[i].id).collect();
    let hidden = app
        .transactions
        .picked
        .iter()
        .filter(|id| !visible.contains(id))
        .count();
    let (mut apply, mut rule, mut pattern) = (false, false, false);
    // A pattern chosen to take the ticked rows too.
    let mut add_to: Option<i64> = None;
    let mut patterns: Vec<(i64, String)> = app
        .data
        .patterns
        .iter()
        .map(|p| (p.id, p.label.clone()))
        .collect();
    patterns.sort_by_key(|p| p.1.to_lowercase());
    let s = &mut app.transactions;
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            if n == 0 {
                ui.label(theme::muted("No rows selected. Tick rows, or Ctrl-click them."));
            } else {
                ui.label(RichText::new(format!("{n} {} selected", if n == 1 { "row" } else { "rows" })).strong());
                if hidden > 0 {
                    ui.label(RichText::new(format!("{hidden} hidden by the filter")).color(theme::WARN))
                        .on_hover_text("Ticked rows that the search or filters hide. A bulk change still applies to them.");
                }
            }
            if ui.add(fastframe_ui::Button::new(format!("Select all {} shown", shown.len()))).clicked() {
                s.picked.extend(shown.iter().map(|&i| app.data.txs[i].id));
            }
            if ui.add_enabled(n > 0, fastframe_ui::Button::new("Clear")).clicked() {
                s.picked.clear();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                rule = ui
                    .add_enabled(n > 0, fastframe_ui::Button::new("Make a rule from these"))
                    .clicked();
                pattern = ui
                    .add_enabled(n > 0, fastframe_ui::Button::new("Make a pattern"))
                    .clicked();
                ui.add_enabled_ui(n > 0, |ui| {
                    theme::dropdown(ui, "bulk_pattern", &mut add_to, "Add to pattern", 170.0, patterns);
                });
            });
        });
        ui.add_space(6.0);
        // The fields stay on screen when no row is ticked, so the table below never moves.
        ui.add_enabled_ui(n > 0, |ui| {
            // Each label sits above its field, so the fields line up in one row in a narrow window.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.vertical(|ui| {
                    ui.label(theme::muted("Category"));
                    ui.add_enabled_ui(!s.bulk.reset, |ui| {
                        // A new name is made only when the change is applied.
                        crate::patterns::category_picker(
                            ui,
                            "bulk_cat",
                            &mut s.bulk.category,
                            &cats,
                            "Leave as it is",
                            190.0,
                        );
                    });
                });
                ui.vertical(|ui| {
                    ui.label(theme::muted("Add tags"));
                    crate::patterns::tag_picker(
                        ui,
                        "bulk_add",
                        &mut s.bulk.add,
                        &app.data,
                        "None",
                        200.0,
                    );
                });
                ui.vertical(|ui| {
                    ui.label(theme::muted("Remove tags"));
                    ui.add(
                        Combobox::multiple("bulk_remove", &mut s.bulk.remove)
                            .placeholder("None")
                            .highlight_matches(true)
                            .empty_text("No tag on these rows")
                            .width(200.0)
                            .items(pairs(held))
                            .create(|_| String::new()),
                    );
                });
                ui.vertical(|ui| {
                    ui.label(""); // lines the box up with the fields
                    ui.add(
                        fastframe_ui::Toggle::new(&mut s.bulk.reset, "Let rules decide")
                            .style(&fastframe_ui::toggle_styles::Checkbox),
                    )
                    .on_hover_text(
                        "Run the rules on these rows. Rows you edited get only your own rules.",
                    );
                });
            });
            s.bulk.remove.retain(|g| !g.is_empty());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let staged = n > 0 && s.bulk.staged();
                let label = format!("Apply to {n} {}", if n == 1 { "row" } else { "rows" });
                // A disabled primary button is unreadable on this dark card, so it shows as a plain one.
                apply = if staged && !busy {
                    ui.add(theme::primary_button(&label)).clicked()
                } else {
                    ui.add_enabled(false, fastframe_ui::Button::new(&label))
                        .on_disabled_hover_text(if busy {
                            "Wait for the save to finish"
                        } else {
                            "Choose a change first"
                        });
                    false
                };
                if ui
                    .add_enabled(staged && !busy, fastframe_ui::Button::new("Discard"))
                    .clicked()
                {
                    s.bulk = Bulk::default();
                }
                if s.bulk_saving {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(theme::muted("Saving"));
                } else if staged {
                    ui.label(theme::muted(summary(&s.bulk, n)));
                } else {
                    // Always one line here, so the card keeps its height.
                    ui.label(theme::muted("Choose a change above, then apply it."));
                }
            });
        });
    });
    if pattern || add_to.is_some() {
        let ids: Vec<i64> = app.transactions.picked.iter().copied().collect();
        app.patterns.start_pattern(&app.data, &ids, add_to);
    }
    if rule {
        let ids: Vec<i64> = app.transactions.picked.iter().copied().collect();
        app.patterns.start_rule(&app.data, &ids);
    }
    if apply {
        let b = &app.transactions.bulk;
        let mut edits = Vec::new();
        for &id in &app.transactions.picked {
            if b.reset {
                edits.push(Edit::Reset(id));
                continue;
            }
            if let Some(c) = &b.category {
                edits.push(Edit::Category(id, Some(c.clone())));
            }
            edits.extend(b.add.iter().map(|g| Edit::AddTag(id, g.clone())));
            edits.extend(b.remove.iter().map(|g| Edit::RemoveTag(id, g.clone())));
        }
        app.transactions.bulk_saving = true;
        app.save_edits(edits, "Rows updated");
    }
}

/// What Apply will do, in a sentence.
fn summary(b: &Bulk, rows: usize) -> String {
    let mut parts = Vec::new();
    if b.reset {
        parts.push("let the rules decide".to_string());
    } else if let Some(c) = &b.category {
        parts.push(format!("set the category to {c}"));
    }
    if !b.add.is_empty() {
        parts.push(format!("add {}", b.add.join(", ")));
    }
    if !b.remove.is_empty() {
        parts.push(format!("remove {}", b.remove.join(", ")));
    }
    format!(
        "Will {} on {rows} {}.",
        parts.join("; "),
        if rows == 1 { "row" } else { "rows" }
    )
}
