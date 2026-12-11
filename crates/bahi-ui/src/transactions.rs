//! Every row, searchable. Select a row to see its full narration or to make a rule from it.

use crate::{App, Screen, data, theme};
use eframe::egui::{self, RichText, Sense};
use egui_extras::{Column, TableBuilder};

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
    /// Index into `Data::txs`.
    pub selected: Option<usize>,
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
    ui.heading("Transactions");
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
        .collect();
    cats.sort();
    cats.dedup();
    let s = &mut app.transactions;
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut s.query)
                .hint_text("Search narration, merchant, category or tag")
                .desired_width(320.0),
        );
        egui::ComboBox::from_id_salt("tx_category")
            .selected_text(s.category.clone().unwrap_or_else(|| "Any category".into()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.category, None, "Any category");
                ui.selectable_value(
                    &mut s.category,
                    Some("Uncategorized".to_string()),
                    "Uncategorized",
                );
                for c in cats {
                    ui.selectable_value(&mut s.category, Some(c.clone()), c);
                }
            });
        egui::ComboBox::from_id_salt("tx_tag")
            .selected_text(s.tag.clone().unwrap_or_else(|| "Any tag".into()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.tag, None, "Any tag");
                for (t, n) in &app.data.tags {
                    ui.selectable_value(&mut s.tag, Some(t.clone()), format!("{t} ({n})"));
                }
            });
        ui.selectable_value(&mut s.dir, Dir::All, "All");
        ui.selectable_value(&mut s.dir, Dir::Debits, "Debits");
        ui.selectable_value(&mut s.dir, Dir::Credits, "Credits");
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
    let mut clicked = None;
    TableBuilder::new(ui)
        .striped(true)
        .sense(Sense::click())
        .max_scroll_height(table_h)
        .column(Column::exact(96.0))
        .column(Column::exact(130.0))
        .column(Column::exact(130.0))
        .column(Column::exact(150.0))
        .column(Column::exact(120.0))
        .column(Column::exact(130.0))
        .column(Column::remainder().clip(true))
        .header(22.0, |mut h| {
            for (i, t) in [
                "Date",
                "Amount",
                "Balance",
                "Merchant",
                "Category",
                "Tags",
                "Narration",
            ]
            .into_iter()
            .enumerate()
            {
                h.col(|ui| {
                    ui.with_layout(
                        if i == 1 || i == 2 {
                            egui::Layout::right_to_left(egui::Align::Center)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Center)
                        },
                        |ui| ui.label(theme::muted(t)),
                    );
                });
            }
        })
        .body(|body| {
            body.rows(22.0, shown.len(), |mut row| {
                let i = shown[row.index()];
                let t = &app.data.txs[i];
                row.set_selected(app.transactions.selected == Some(i));
                row.col(|ui| {
                    ui.label(RichText::new(t.txn.date.format("%d %b %Y").to_string()).monospace());
                });
                row.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let r = RichText::new(theme::inr(t.txn.amount, true)).monospace();
                        ui.label(if t.txn.amount > 0 {
                            r.color(theme::CREDIT)
                        } else {
                            r
                        });
                    });
                });
                row.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(theme::inr(t.txn.balance, false))
                                .monospace()
                                .color(theme::MUTED),
                        )
                    });
                });
                row.col(|ui| {
                    ui.label(t.merchant.as_deref().unwrap_or(""));
                });
                row.col(|ui| {
                    match t.category.as_deref() {
                        Some(c) => ui.label(c),
                        None => ui.label(theme::muted("Uncategorized")),
                    };
                });
                row.col(|ui| {
                    let all = t.all_tags();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for g in &all {
                            theme::dot(ui, app.data.tag_color(g));
                            ui.label(theme::muted(g.clone()));
                        }
                    })
                    .response
                    .on_hover_text(all.join(", "));
                });
                row.col(|ui| {
                    ui.label(&t.txn.narration);
                });
                if row.response().clicked() {
                    clicked = Some(i);
                }
            });
        });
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
            if ui.button("Make a rule from this").clicked() {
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
                egui::TextEdit::singleline(&mut s.new_tag)
                    .hint_text("Add a tag")
                    .desired_width(120.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add tag").clicked() || enter) && !s.new_tag.trim().is_empty() {
                add = Some(std::mem::take(&mut s.new_tag));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::muted("Ideas"));
            for (tag, hint) in bahi_core::tags::PRESETS {
                if !manual.iter().chain(&auto).any(|g| g == tag)
                    && ui.small_button(tag).on_hover_text(hint).clicked()
                {
                    add = Some(tag.to_string());
                }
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
