//! Your own merchant rules. They run before the built-in ones, so they can override them.

use crate::{App, theme};
use bahi_core::patterns as core;
use eframe::egui::{self, RichText};
use egui_extras::{Size, StripBuilder};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct State {
    merchant: String,
    category: String,
    regex: String,
    /// A narration to try the rule on.
    sample: String,
    /// Narrations no rule matches, grouped. Built on demand, cleared when data changes.
    pub unmatched: Option<Vec<Unmatched>>,
    /// The answer being typed for each prompt, by the prompt's regex.
    prompts: HashMap<String, Prompt>,
    /// Prompts the user skipped. Kept for this session only.
    skipped: HashSet<String>,
    shown: usize,
    /// "Also tag with" in the new-rule form.
    tags: String,
    tag_name: String,
    tag_regex: String,
    /// The color being tried in the picker, and the tag it is for.
    pick: Option<(String, egui::Color32)>,
}

#[derive(Default)]
struct Prompt {
    merchant: Option<String>,
    category: Option<String>,
    /// Typed when the user picks "New category".
    new_category: String,
    tags: String,
}

/// The category list entry that opens a text field for a new one.
const NEW: &str = "New category...";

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
                        tag_rules(app, ui);
                        tag_list(app, ui);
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
            ui.label(theme::muted("Also tag with"));
            ui.add(
                egui::TextEdit::singleline(&mut s.tags)
                    .hint_text("team lunch, office (optional, comma separated)")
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
                let (regex, tags) = (s.regex.clone(), std::mem::take(&mut s.tags));
                s.merchant.clear();
                s.category.clear();
                s.regex.clear();
                if let Err(e) = add_tags(&app.store, &tags, &regex) {
                    app.error = Some(e);
                }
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

/// Make one tag rule per comma-separated tag. Every tag is checked before any is stored.
fn add_tags(store: &bahi_core::store::Store, tags: &str, regex: &str) -> Result<(), String> {
    let list: Vec<&str> = tags.split(',').filter(|t| !t.trim().is_empty()).collect();
    for t in &list {
        bahi_core::tags::normalize(t).ok_or_else(|| {
            format!(
                "\"{}\" is not a tag. A tag is 1 to {} characters.",
                t.trim(),
                bahi_core::tags::MAX_LEN
            )
        })?;
    }
    for t in list {
        store.add_tag_rule(t, regex)?;
    }
    Ok(())
}

fn tag_rules(app: &mut App, ui: &mut egui::Ui) {
    theme::section(ui, "Tag rules");
    ui.label(theme::muted(
        "A tag rule adds a tag to every row whose narration matches, old rows too. Tags sit beside the category: Food, tagged team lunch.",
    ).size(12.0));
    let mut delete = None;
    if !app.data.tag_rules.is_empty() {
        egui::Grid::new("tag_rule_list")
            .num_columns(3)
            .striped(true)
            .spacing([14.0, 6.0])
            .show(ui, |ui| {
                for r in &app.data.tag_rules {
                    ui.label(&r.tag);
                    ui.label(RichText::new(&r.regex).monospace());
                    if ui.small_button("Delete").clicked() {
                        delete = Some(r.id);
                    }
                    ui.end_row();
                }
            });
    }
    let s = &mut app.patterns;
    let mut add = false;
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut s.tag_name)
                .hint_text("Tag")
                .desired_width(130.0),
        );
        ui.add(
            egui::TextEdit::singleline(&mut s.tag_regex)
                .font(egui::TextStyle::Monospace)
                .hint_text("Regex, like SWIGGY")
                .desired_width(180.0),
        );
        let ready = !s.tag_name.trim().is_empty() && !s.tag_regex.is_empty();
        add = ui
            .add_enabled(ready, egui::Button::new("Add tag rule"))
            .clicked();
    });
    if add {
        match app
            .store
            .add_tag_rule(&app.patterns.tag_name, &app.patterns.tag_regex)
        {
            Ok(_) => {
                app.patterns.tag_name.clear();
                app.patterns.tag_regex.clear();
                app.reload();
            }
            Err(e) => app.error = Some(e),
        }
    }
    preset_buttons(ui, &mut app.patterns.tag_name);
    if let Some(id) = delete {
        if let Err(e) = app.store.delete_tag_rule(id) {
            app.error = Some(e.to_string());
        }
        app.reload();
    }
}

/// Small buttons for the preset tags. A click puts the tag in `target`.
pub fn preset_buttons(ui: &mut egui::Ui, target: &mut String) {
    egui::CollapsingHeader::new(theme::muted("Tag ideas")).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (tag, hint) in bahi_core::tags::PRESETS {
                if ui.small_button(tag).on_hover_text(hint).clicked() {
                    *target = tag.to_string();
                }
            }
        });
    });
}

fn not_matched(app: &mut App, ui: &mut egui::Ui) {
    theme::section(ui, "Debits no rule matches yet");
    let list: Vec<Unmatched> = app
        .patterns
        .unmatched
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|u| !app.patterns.skipped.contains(&u.suggestion))
        .collect();
    if list.is_empty() {
        ui.label(theme::muted(
            "Every debit has a rule, or you skipped the rest.",
        ));
        return;
    }
    ui.label(theme::muted(format!(
        "{} groups, biggest first. Choose a category and add the rule. It joins Your rules and applies to every matching row.",
        list.len()
    )).size(12.0));
    let cats = core::categories(&app.data.user_patterns);
    if app.patterns.shown == 0 {
        app.patterns.shown = 8;
    }
    let mut add = None;
    let mut edit = None;
    let mut skip = None;
    for u in list.iter().take(app.patterns.shown) {
        let p = app
            .patterns
            .prompts
            .entry(u.suggestion.clone())
            .or_default();
        let merchant = p
            .merchant
            .get_or_insert_with(|| core::guess_merchant(&u.sample))
            .clone();
        let mut merchant = merchant;
        egui::Frame::new()
            .fill(theme::RAISED)
            .corner_radius(6.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(RichText::new(&u.sample).monospace().size(12.0)).truncate(),
                )
                .on_hover_text(&u.sample);
                ui.label(
                    theme::muted(format!(
                        "{} rows, {} spent",
                        u.count,
                        theme::inr(u.spent, false)
                    ))
                    .size(12.0),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut merchant)
                            .hint_text("Merchant")
                            .desired_width(130.0),
                    );
                    let shown = match p.category.as_deref() {
                        None => "Category".to_string(),
                        Some(NEW) => NEW.to_string(),
                        Some(c) => c.to_string(),
                    };
                    egui::ComboBox::from_id_salt(("prompt_cat", &u.suggestion))
                        .selected_text(shown)
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut p.category, Some(NEW.to_string()), NEW);
                            for c in &cats {
                                ui.selectable_value(&mut p.category, Some(c.clone()), c);
                            }
                        });
                });
                if p.category.as_deref() == Some(NEW) {
                    ui.add(
                        egui::TextEdit::singleline(&mut p.new_category)
                            .hint_text("Name of the new category")
                            .desired_width(290.0),
                    );
                }
                ui.add(
                    egui::TextEdit::singleline(&mut p.tags)
                        .hint_text("Tags (optional, comma separated)")
                        .desired_width(290.0),
                );
                let category = match p.category.as_deref() {
                    Some(NEW) => p.new_category.trim().to_string(),
                    Some(c) => c.to_string(),
                    None => String::new(),
                };
                ui.horizontal(|ui| {
                    let ready = !merchant.trim().is_empty() && !category.is_empty();
                    if ui
                        .add_enabled(ready, egui::Button::new("Add rule"))
                        .clicked()
                    {
                        add = Some((
                            u.suggestion.clone(),
                            merchant.trim().to_string(),
                            category,
                            p.tags.clone(),
                        ));
                    }
                    if ui.button("Edit regex").clicked() {
                        edit = Some(u.clone());
                    }
                    if ui.button("Skip").clicked() {
                        skip = Some(u.suggestion.clone());
                    }
                });
            });
        p.merchant = Some(merchant);
        ui.add_space(4.0);
    }
    if list.len() > app.patterns.shown && ui.button("Show more").clicked() {
        app.patterns.shown += 8;
    }
    if let Some(u) = edit {
        app.patterns.sample = u.sample.clone();
        app.patterns.regex = u.suggestion.clone();
        app.patterns.merchant = app
            .patterns
            .prompts
            .get(&u.suggestion)
            .and_then(|p| p.merchant.clone())
            .unwrap_or_default();
    }
    if let Some(k) = skip {
        app.patterns.skipped.insert(k);
    }
    if let Some((regex, merchant, category, tags)) = add {
        match app.store.add_pattern(&merchant, &category, &regex) {
            Ok(_) => {
                if let Err(e) = add_tags(&app.store, &tags, &regex) {
                    app.error = Some(e);
                }
                app.patterns.prompts.remove(&regex);
                app.reload();
            }
            Err(e) => app.error = Some(format!("{e:?}")),
        }
    }
}

/// What the color menu asked for.
enum ColorAction {
    Set(String, String),
    Clear(String),
}

/// Every tag with its color. A click on the dot opens the color menu.
fn tag_list(app: &mut App, ui: &mut egui::Ui) {
    if app.data.tags.is_empty() {
        return;
    }
    theme::section(ui, "Tags and colors");
    ui.label(
        theme::muted("A new tag gets the next unused preset color. Click a dot to change it.")
            .size(12.0),
    );
    let mut action = None;
    let tags = app.data.tags.clone();
    for (tag, n) in &tags {
        ui.horizontal(|ui| {
            let current = app.data.tag_color(tag);
            let dot = match current {
                Some(c) => RichText::new("\u{25CF}").color(c).size(16.0),
                None => RichText::new("\u{25CB}").color(theme::MUTED).size(16.0),
            };
            ui.menu_button(dot, |ui| color_menu(app, ui, tag, current, &mut action));
            ui.label(tag);
            ui.label(theme::muted(format!("{n} rows")).size(12.0));
        });
    }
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
            if ui.button("Use this color").clicked() {
                let hex = bahi_core::tags::hex((c.r(), c.g(), c.b()));
                *action = Some(ColorAction::Set(tag.to_string(), hex));
                ui.close();
            }
        }
    });
    if current.is_some() && ui.button("Remove color").clicked() {
        *action = Some(ColorAction::Clear(tag.to_string()));
        ui.close();
    }
}
