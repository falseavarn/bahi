//! Your own merchant rules. They run before the built-in ones, so they can override them.

use crate::{App, theme};
use bahi_core::patterns as core;
use eframe::egui::{self, RichText};
use egui_extras::{Size, StripBuilder};
use std::collections::HashMap;

#[derive(Default)]
pub struct State {
    merchant: String,
    category: String,
    regex: String,
    /// A narration to try the rule on.
    sample: String,
    /// Narrations no rule matches, grouped. Built on demand, cleared when data changes.
    pub unmatched: Option<Vec<Unmatched>>,
}

#[derive(Clone)]
pub struct Unmatched {
    suggestion: String,
    sample: String,
    count: usize,
    spent: i64,
}

impl State {
    /// Fill the form from a row. The regex is a guess for the user to edit.
    pub fn start_from(&mut self, narration: &str, merchant: Option<&str>) {
        self.sample = narration.to_string();
        self.regex = core::suggest(narration);
        if let Some(m) = merchant {
            self.merchant = m.to_string();
        }
    }
}

fn unmatched(app: &App) -> Vec<Unmatched> {
    let mut m: HashMap<String, Unmatched> = HashMap::new();
    for t in app
        .data
        .txs
        .iter()
        .filter(|t| t.category.is_none() && t.txn.amount < 0)
    {
        let key = core::suggest(&t.txn.narration);
        let u = m.entry(key.clone()).or_insert(Unmatched {
            suggestion: key,
            sample: t.txn.narration.clone(),
            count: 0,
            spent: 0,
        });
        u.count += 1;
        u.spent -= t.txn.amount;
    }
    let mut v: Vec<Unmatched> = m.into_values().collect();
    v.sort_by(|a, b| b.spent.cmp(&a.spent).then(a.suggestion.cmp(&b.suggestion)));
    v.truncate(40);
    v
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Patterns");
    if app.patterns.unmatched.is_none() {
        app.patterns.unmatched = Some(unmatched(app));
    }
    StripBuilder::new(ui)
        .size(Size::remainder())
        .size(Size::exact(380.0))
        .horizontal(|mut strip| {
            strip.cell(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("patterns_left")
                    .show(ui, |ui| {
                        form(app, ui);
                        mine(app, ui);
                        built_in(ui);
                    });
            });
            strip.cell(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("patterns_right")
                    .show(ui, |ui| not_matched(app, ui));
            });
        });
}

fn form(app: &mut App, ui: &mut egui::Ui) {
    theme::section(ui, "New rule");
    let s = &mut app.patterns;
    egui::Grid::new("rule_form")
        .num_columns(2)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            ui.label(theme::muted("Merchant"));
            ui.add(
                egui::TextEdit::singleline(&mut s.merchant)
                    .hint_text("Landlord")
                    .desired_width(280.0),
            );
            ui.end_row();
            ui.label(theme::muted("Category"));
            ui.add(
                egui::TextEdit::singleline(&mut s.category)
                    .hint_text("Rent")
                    .desired_width(280.0),
            );
            ui.end_row();
            ui.label(theme::muted("Regex"));
            ui.add(
                egui::TextEdit::singleline(&mut s.regex)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("JANESMITH")
                    .desired_width(280.0),
            );
            ui.end_row();
            ui.label(theme::muted("Try it on"));
            ui.add(
                egui::TextEdit::singleline(&mut s.sample)
                    .hint_text("Paste a narration")
                    .desired_width(280.0),
            );
            ui.end_row();
        });
    let check = if s.regex.is_empty() {
        None
    } else {
        Some(core::validate(&s.regex))
    };
    match &check {
        Some(Err(e)) => {
            ui.label(
                RichText::new(format!(
                    "Not a valid regex: {}",
                    e.lines().last().unwrap_or("")
                ))
                .color(theme::WARN),
            );
        }
        Some(Ok(())) if !s.sample.is_empty() => {
            let re = core::is_match(&s.regex, &s.sample);
            ui.label(if re {
                RichText::new("This rule matches the sample.").color(theme::CREDIT)
            } else {
                RichText::new("This rule does not match the sample.").color(theme::WARN)
            });
            match app.data.categorizer.categorize(&s.sample) {
                Some(p) => ui.label(theme::muted(format!(
                    "Today the sample is {} ({}).",
                    p.merchant, p.category
                ))),
                None => ui.label(theme::muted("Today no rule matches the sample.")),
            };
        }
        _ => {}
    }
    ui.label(theme::muted("Rules see the narration in capitals with the spaces removed, so write JANESMITH, not Jane Smith.").size(12.0));
    let ready = !s.merchant.trim().is_empty()
        && !s.category.trim().is_empty()
        && matches!(check, Some(Ok(())));
    if ui
        .add_enabled(ready, theme::primary_button("Add rule"))
        .clicked()
    {
        match app
            .store
            .add_pattern(s.merchant.trim(), s.category.trim(), &s.regex)
        {
            Ok(_) => {
                s.merchant.clear();
                s.category.clear();
                s.regex.clear();
                app.reload();
            }
            Err(e) => app.error = Some(format!("{e:?}")),
        }
    }
}

fn mine(app: &mut App, ui: &mut egui::Ui) {
    theme::section(ui, "Your rules");
    if app.data.user_patterns.is_empty() {
        ui.label(theme::muted("None yet. Built-in rules cover common merchants. Add your own for people, a landlord or an employer."));
        return;
    }
    let mut delete = None;
    egui::Grid::new("my_rules")
        .num_columns(4)
        .striped(true)
        .spacing([14.0, 6.0])
        .show(ui, |ui| {
            for p in &app.data.user_patterns {
                ui.label(&p.merchant);
                ui.label(&p.category);
                ui.label(RichText::new(&p.regex).monospace());
                if ui.small_button("Delete").clicked() {
                    delete = Some(p.id);
                }
                ui.end_row();
            }
        });
    if let Some(id) = delete {
        if let Err(e) = app.store.delete_pattern(id) {
            app.error = Some(e.to_string());
        }
        app.reload();
    }
}

fn built_in(ui: &mut egui::Ui) {
    let seed = core::seed();
    ui.add_space(8.0);
    egui::CollapsingHeader::new(theme::muted(format!("Built-in rules ({})", seed.len()))).show(
        ui,
        |ui| {
            egui::Grid::new("seed_rules")
                .num_columns(3)
                .striped(true)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    for p in &seed {
                        ui.label(&p.merchant);
                        ui.label(theme::muted(&p.category));
                        ui.label(RichText::new(&p.regex).monospace().size(12.0));
                        ui.end_row();
                    }
                });
        },
    );
}

fn not_matched(app: &mut App, ui: &mut egui::Ui) {
    theme::section(ui, "Debits no rule matches yet");
    let list = app.patterns.unmatched.clone().unwrap_or_default();
    if list.is_empty() {
        ui.label(theme::muted("Every debit has a rule."));
        return;
    }
    ui.label(theme::muted("Biggest first. Use fills the form with a regex to edit.").size(12.0));
    let mut pick = None;
    for (i, u) in list.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Use").clicked() {
                    pick = Some(i);
                }
                ui.label(
                    RichText::new(theme::inr(u.spent, false))
                        .monospace()
                        .size(12.0),
                );
                ui.label(theme::muted(format!("{}x", u.count)).size(12.0));
                ui.add(
                    egui::Label::new(RichText::new(&u.sample).monospace().size(12.0)).truncate(),
                )
                .on_hover_text(&u.sample);
            });
        });
    }
    if let Some(i) = pick {
        let u = &list[i];
        app.patterns.sample = u.sample.clone();
        app.patterns.regex = u.suggestion.clone();
    }
}
