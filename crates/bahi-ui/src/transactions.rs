//! Every row, searchable. Select a row to see its full narration or to make a rule from it.

use crate::{App, Screen, data, theme};
use eframe::egui::{self, RichText};
use fastframe_ui::{Column, Combobox, Size, Table, TableCell, TableDelegate, TableState};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Dir {
    #[default]
    All,
    Debits,
    Credits,
}

#[derive(Default)]
pub struct State {
    query: String,
    category: Option<String>,
    tag: Option<String>,
    new_tag: String,
    dir: Dir,
    /// Edit mode: the Category and Tags cells become fields.
    editing: bool,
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
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.data.txs.is_empty() {
        ui.add_space(24.0);
        ui.label("No transactions yet.");
        ui.label(theme::muted(
            "Import a statement on the Accounts screen (Ctrl+5).",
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
    ui.horizontal(|ui| {
        ui.add(
            fastframe_ui::Input::new(&mut s.query)
                .placeholder("Search narration, merchant, category or tag")
                .width(320.0),
        );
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
        theme::choice(ui, &mut s.editing, &[(false, "View"), (true, "Edit")]);
        theme::choice(
            ui,
            &mut s.dir,
            &[
                (Dir::All, "All"),
                (Dir::Debits, "Debits"),
                (Dir::Credits, "Credits"),
            ],
        );
    });

    let q = s.query.to_lowercase();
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
                && (q.is_empty()
                    || [
                        Some(t.txn.narration.as_str()),
                        t.merchant.as_deref(),
                        t.category.as_deref(),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|f| f.to_lowercase().contains(&q))
                    || t.all_tags().iter().any(|g| g.contains(&q)))
        })
        .map(|(i, _)| i)
        .collect();
    let (debits, credits) = shown.iter().fold((0i64, 0i64), |(d, c), &i| {
        let a = app.data.txs[i].txn.amount;
        if a < 0 { (d - a, c) } else { (d, c + a) }
    });
    ui.horizontal(|ui| {
        ui.label(theme::muted(format!("{} rows", shown.len())));
        ui.label(theme::muted("Debits"));
        ui.label(RichText::new(theme::inr(debits, false)).monospace());
        ui.label(theme::muted("Credits"));
        ui.label(RichText::new(theme::inr(credits, false)).monospace());
    });

    let detail_h = if app.transactions.selected.is_some() {
        180.0
    } else {
        0.0
    };
    let table_h = (ui.available_height() - detail_h - 8.0).max(120.0);
    let edit = app.transactions.editing;
    let columns = [
        Column::new("date", "Date").width(110.0),
        Column::new("amount", "Amount").width(130.0).text_right(),
        Column::new("balance", "Balance").width(130.0).text_right(),
        Column::new("merchant", "Merchant").width(150.0),
        Column::new("category", "Category").width(if edit { 190.0 } else { 130.0 }),
        Column::new("tags", "Tags").width(if edit { 240.0 } else { 130.0 }),
        Column::new("narration", "Narration").width(300.0).fill(),
    ];
    let mut table_state = std::mem::take(&mut app.transactions.table);
    match app.transactions.selected {
        Some(i) => table_state.selection.select(i as u64),
        None => table_state.selection.clear(),
    }
    let mut cat_names: Vec<String> = app.data.categories.iter().map(|c| c.0.clone()).collect();
    for t in &app.data.txs {
        if let Some(c) = &t.category {
            if !cat_names.contains(c) {
                cat_names.push(c.clone());
            }
        }
    }
    let mut rows = Rows {
        data: &app.data,
        shown: &shown,
        edit,
        cats: cat_names.iter().map(|c| (c.clone(), c.clone())).collect(),
        tag_items: app.data.tags.iter().map(|t| (t.0.clone(), t.0.clone())).collect(),
        changes: Vec::new(),
    };
    let mut table = Table::new(&mut table_state, &columns)
        .id_salt("transactions")
        .size(Size::Small)
        .bordered(false)
        .stripe(true)
        .max_height(table_h);
    if edit {
        table = table.row_height(34.0);
    }
    let resp = table.show(ui, &mut rows);
    let changes = std::mem::take(&mut rows.changes);
    app.transactions.table = table_state;
    if !changes.is_empty() {
        for c in changes {
            let result = match c {
                Change::Category(id, c) => app.store.set_txn_category(id, c.as_deref()),
                Change::AddTag(id, g) => app.store.add_tag(id, &g),
                Change::RemoveTag(id, g) => app.store.remove_tag(id, &g).map_err(|e| e.to_string()),
            };
            if let Err(e) = result {
                app.error = Some(e);
            }
        }
        // Reload so every list sees a new category or tag. The row stays selected.
        let keep = app.transactions.selected;
        app.reload();
        app.transactions.selected = keep;
    }
    let clicked = resp.clicked.map(|row| shown[row]);
    if let Some(i) = clicked {
        app.transactions.selected = if app.transactions.selected == Some(i) {
            None
        } else {
            Some(i)
        };
    }

    if let Some(i) = app.transactions.selected {
        let t = &app.data.txs[i];
        let account = app
            .data
            .accounts
            .iter()
            .find(|a| a.account.id == t.account_id)
            .map(|a| data::account_name(&a.account))
            .unwrap_or_default();
        let narration = t.txn.narration.clone();
        let (id, manual, auto) = (t.id, t.tags.clone(), t.auto_tags.clone());
        let merchant = t.merchant.clone();
        let mut remove: Option<String> = None;
        let mut add: Option<String> = None;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&narration).monospace());
        });
        ui.horizontal(|ui| {
            ui.label(theme::muted(format!(
                "{account}, reference {}",
                if t.txn.reference.is_empty() {
                    "none"
                } else {
                    &t.txn.reference
                }
            )));
            if ui
                .add(fastframe_ui::Button::new("Make a rule from this"))
                .clicked()
            {
                app.patterns.start_from(&narration, merchant.as_deref());
                app.screen = Screen::Patterns;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::muted("Tags"));
            for g in &manual {
                if ui
                    .small_button(format!("{g}  \u{00D7}"))
                    .on_hover_text("Remove this tag")
                    .clicked()
                {
                    remove = Some(g.clone());
                }
            }
            for g in &auto {
                ui.label(theme::muted(format!("{g} (from a rule)")));
            }
            if manual.is_empty() && auto.is_empty() {
                ui.label(theme::muted("none"));
            }
            let s = &mut app.transactions;
            let r = ui.add(
                fastframe_ui::Input::new(&mut s.new_tag)
                    .placeholder("Add a tag")
                    .width(120.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.add(fastframe_ui::Button::new("Add tag")).clicked() || enter)
                && !s.new_tag.trim().is_empty()
            {
                add = Some(std::mem::take(&mut s.new_tag));
            }
        });
        if remove.is_some() || add.is_some() {
            let result = match (&remove, &add) {
                (Some(g), _) => app.store.remove_tag(id, g).map_err(|e| e.to_string()),
                (_, Some(g)) => app.store.add_tag(id, g),
                _ => Ok(()),
            };
            if let Err(e) = result {
                app.error = Some(e);
            }
            let keep = app.transactions.selected;
            app.reload();
            app.transactions.selected = keep;
        }
    }
}

/// The rows of the Transactions table: `shown` holds indices into `Data::txs`.
struct Rows<'a> {
    data: &'a data::Data,
    shown: &'a [usize],
    edit: bool,
    /// Every category, as (value, label) for a combobox.
    cats: Vec<(String, String)>,
    tag_items: Vec<(String, String)>,
    /// What the user changed this frame.
    changes: Vec<Change>,
}

/// One edit made in a cell, by row id.
enum Change {
    Category(i64, Option<String>),
    AddTag(i64, String),
    RemoveTag(i64, String),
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
        match cell.column {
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
                let mut v = t.category.clone();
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
                if v != t.category {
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
                let mut v = t.tags.clone();
                ui.add(
                    Combobox::multiple(("tx_tags", t.id), &mut v)
                        .placeholder("Add a tag")
                        .highlight_matches(true)
                        .width((cell.rect.width() - 12.0).max(80.0))
                        .items(self.tag_items.clone())
                        .create(|s| bahi_core::tags::normalize(s).unwrap_or_default()),
                );
                v.retain(|g| !g.is_empty());
                for g in v.iter().filter(|g| !t.tags.contains(g)) {
                    self.changes.push(Change::AddTag(t.id, g.clone()));
                }
                for g in t.tags.iter().filter(|g| !v.contains(g)) {
                    self.changes.push(Change::RemoveTag(t.id, g.clone()));
                }
            }
            5 => {
                let all = t.all_tags();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for g in &all {
                        theme::dot(ui, self.data.tag_color(g));
                        ui.label(theme::muted(g.clone()));
                    }
                })
                .response
                .on_hover_text(all.join(", "));
            }
            _ => {
                cell.label(ui, t.txn.narration.clone());
            }
        }
    }
}
