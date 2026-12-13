//! Charges that repeat (daily, weekly, monthly, quarterly), in groups the user makes. Auto-sort
//! rules put new charges in a group by themselves; a group picked by hand always wins.

use crate::{App, theme};
use bahi_core::recurring::{self, Cadence, Rule, RuleField, Series};
use bahi_core::store::Store;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use fastframe_ui::{Button, Combobox, Input, Tint};
use std::collections::HashMap;

#[derive(Clone, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    All,
    Group(String),
    Ungrouped,
}

/// A change to the store, and what the screen does when it worked.
type Asked = (
    Box<dyn FnOnce(&Store) -> Result<(), String> + Send>,
    Box<dyn FnOnce(&mut State)>,
);

pub struct State {
    asked: Vec<Asked>,
    cadence: Option<Cadence>,
    show_lapsed: bool,
    tab: Tab,
    rules_open: bool,
    /// The text of the inline "new group" field while it is open.
    new_group: Option<String>,
    /// The new name while the selected group is being renamed.
    rename: Option<String>,
    confirm_delete: bool,
    rule_field: RuleField,
    rule_value: String,
    rule_group: Option<String>,
    /// The rule being changed, if the form holds an existing rule.
    rule_edit: Option<i64>,
    error: Option<String>,
    // What the store holds, read again after each change here.
    loaded: bool,
    groups: Vec<String>,
    by_hand: HashMap<String, String>,
    rules: Vec<Rule>,
    // The series, found again only when the data, the account or the transfers switch changes.
    key: Option<(u64, Option<i64>)>,
    series: Vec<Series>,
}

impl Default for State {
    fn default() -> Self {
        State {
            cadence: None,
            show_lapsed: false,
            tab: Tab::All,
            rules_open: std::env::var_os("BAHI_RULES").is_some(), // dev hook for screenshots
            new_group: None,
            rename: None,
            confirm_delete: false,
            rule_field: RuleField::Merchant,
            rule_value: String::new(),
            rule_group: None,
            rule_edit: None,
            asked: Vec::new(),
            error: None,
            loaded: false,
            groups: Vec::new(),
            by_hand: HashMap::new(),
            rules: Vec::new(),
            key: None,
            series: Vec::new(),
        }
    }
}

impl State {
    fn reload(&mut self, store: &Store) {
        let read = || -> Result<_, String> {
            Ok((
                store.rec_groups().map_err(|e| e.to_string())?,
                store.rec_assign().map_err(|e| e.to_string())?,
                store.rec_rules().map_err(|e| e.to_string())?,
            ))
        };
        match read() {
            Ok((g, a, r)) => {
                (self.groups, self.by_hand, self.rules, self.loaded) = (g, a, r, true);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Ask for a change to the groups or their rules. It goes to the job queue at the end of
    /// the frame.
    fn change(&mut self, f: impl FnOnce(&Store) -> Result<(), String> + Send + 'static) {
        self.change_then(f, |_| {});
    }

    /// `then` runs when the change worked.
    fn change_then(
        &mut self,
        f: impl FnOnce(&Store) -> Result<(), String> + Send + 'static,
        then: impl FnOnce(&mut State) + 'static,
    ) {
        self.asked.push((Box::new(f), Box::new(then)));
    }

    /// Read the groups and rules again on the next frame.
    pub fn stale(&mut self) {
        self.loaded = false;
    }
}

fn empty(ui: &mut egui::Ui, hidden_lapsed: usize) {
    ui.add_space(16.0);
    ui.label("No recurring charges to show.");
    ui.label(theme::muted(
        "A charge counts when the same payee is paid on a steady rhythm: daily (7 payments), weekly (4), monthly (3) or quarterly (3).",
    ));
    ui.label(theme::muted(
        "A charge no pattern matches is found by the words in its narration, and shows as Uncategorized.",
    ));
    if hidden_lapsed > 0 {
        ui.label(theme::muted(format!(
            "{hidden_lapsed} lapsed charges are hidden. Tick Show lapsed to see them."
        )));
    }
}

fn tab_button(ui: &mut egui::Ui, label: String, on: bool) -> bool {
    // The same look as the cadence control: the current tab is tinted and pressed in, not a solid fill.
    let b = Button::new(label).small();
    ui.add(if on {
        b.tint(Tint::Primary).selected(true)
    } else {
        b
    })
    .clicked()
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    screen(app, ui);
    for (work, then) in std::mem::take(&mut app.recurring.asked) {
        app.run(
            "Saving recurring groups",
            move |s| work(s).map(|()| String::new()),
            |app, ok| {
                if ok {
                    then(&mut app.recurring);
                }
            },
        );
    }
}

fn screen(app: &mut App, ui: &mut egui::Ui) {
    let Some(as_of) = app.data.as_of else {
        ui.add_space(24.0);
        ui.label("Nothing to show yet.");
        ui.label(theme::muted(
            "Import a statement on the Accounts screen (Ctrl+6).",
        ));
        return;
    };
    let key = (app.data.version, app.account);
    let stale = app.recurring.key != Some(key);
    let found = stale.then(|| {
        recurring::detect(
            &app.data.recurring_input(app.account),
            &bahi_core::reports::Options { exclude: vec![] },
            as_of,
        )
    });
    let s = &mut app.recurring;
    if let Some(found) = found {
        s.series = found;
        s.key = Some(key);
    }
    if !s.loaded {
        s.reload(&app.store);
    }
    // A tab whose group was deleted or renamed elsewhere falls back to All.
    if let Tab::Group(g) = &s.tab
        && !s.groups.contains(g)
    {
        s.tab = Tab::All;
    }

    // Each series with the group it lands in, and whether a rule chose it.
    let placed: Vec<Option<(String, bool)>> = s
        .series
        .iter()
        .map(|x| recurring::group_of(x, &s.by_hand, &s.rules))
        .collect();
    let in_tab = |i: usize, tab: &Tab| match tab {
        Tab::All => true,
        Tab::Ungrouped => placed[i].is_none(),
        Tab::Group(g) => placed[i].as_ref().is_some_and(|p| &p.0 == g),
    };
    let passes = |i: usize, s: &State| {
        let x = &s.series[i];
        s.cadence.is_none_or(|c| c == x.cadence) && (s.show_lapsed || x.active)
    };
    let hidden_lapsed = (0..s.series.len())
        .filter(|&i| {
            !s.series[i].active
                && !s.show_lapsed
                && s.cadence.is_none_or(|c| c == s.series[i].cadence)
        })
        .count();

    // Row 1: how often it repeats, and the two things that change what is listed.
    egui::Sides::new().height(30.0).show(
        ui,
        |ui| {
            theme::choice(
                ui,
                &mut s.cadence,
                &[
                    (None, "Any"),
                    (Some(Cadence::Daily), "Daily"),
                    (Some(Cadence::Weekly), "Weekly"),
                    (Some(Cadence::Monthly), "Monthly"),
                    (Some(Cadence::Quarterly), "Quarterly"),
                ],
            );
        },
        |ui| {
            let label = if s.rules_open {
                "Hide auto-sort rules"
            } else {
                "Auto-sort rules"
            };
            if ui
                .add(Button::new(format!("{}  {label}", icon::SORT_ASCENDING)))
                .clicked()
            {
                s.rules_open = !s.rules_open;
            }
            ui.add(
                fastframe_ui::Toggle::new(&mut s.show_lapsed, "Show lapsed")
                    .style(&fastframe_ui::toggle_styles::Checkbox),
            )
            .on_hover_text(
                "Charges that have not come again for a while, so they may be cancelled",
            );
        },
    );

    // Row 2: the group tabs. They wrap, so no tab is ever cut off.
    ui.add_space(4.0);
    let count = |tab: &Tab, s: &State| {
        (0..s.series.len())
            .filter(|&i| passes(i, s) && in_tab(i, tab))
            .count()
    };
    let mut next_tab = None;
    let mut open_new = false;
    ui.horizontal_wrapped(|ui| {
        let tabs: Vec<(Tab, String)> = std::iter::once((Tab::All, "All".to_string()))
            .chain(s.groups.iter().map(|g| (Tab::Group(g.clone()), g.clone())))
            .chain(std::iter::once((Tab::Ungrouped, "Ungrouped".to_string())))
            .collect();
        for (tab, name) in tabs {
            let label = format!("{name}  {}", count(&tab, s));
            if tab_button(ui, label, s.tab == tab) {
                next_tab = Some(tab);
            }
        }
        if s.new_group.is_none()
            && ui
                .add(Button::ghost(format!("{}  New group", icon::PLUS)).small())
                .clicked()
        {
            open_new = true;
        }
    });
    if let Some(t) = next_tab {
        s.tab = t;
        s.rename = None;
        s.confirm_delete = false;
    }
    if open_new {
        s.new_group = Some(String::new());
    }
    if let Some(mut name) = s.new_group.take() {
        let mut keep = true;
        ui.horizontal(|ui| {
            let r = ui.add(
                Input::new(&mut name)
                    .placeholder("Group name, like Subscriptions")
                    .width(240.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let add = ui
                .add_enabled(
                    !name.trim().is_empty(),
                    theme::submit_button(!name.trim().is_empty(), "Add group"),
                )
                .clicked()
                || (enter && !name.trim().is_empty());
            if add {
                let n = name.clone();
                let made = name.trim().to_string();
                s.change_then(
                    move |st| st.add_rec_group(&n).map(|_| ()),
                    |s| {
                        s.tab = Tab::Group(made);
                        s.new_group = None;
                    },
                );
            }
            if ui.add(Button::new("Cancel")).clicked() || esc {
                keep = false;
            }
        });
        if keep {
            s.new_group = Some(name);
        }
    }

    // The totals of what is listed, and what can be done to the chosen group.
    let listed: Vec<usize> = (0..s.series.len())
        .filter(|&i| passes(i, s) && in_tab(i, &s.tab))
        .collect();
    let monthly: i64 = listed
        .iter()
        .filter(|&&i| s.series[i].active)
        .map(|&i| s.series[i].per_month())
        .sum();
    ui.add_space(2.0);
    let mut unhide = false;
    egui::Sides::new().height(30.0).show(
        ui,
        |ui| {
            ui.label(
                RichText::new(theme::inr(monthly, false))
                    .monospace()
                    .size(20.0)
                    .strong(),
            );
            ui.label(theme::muted("a month, about"));
            ui.label(RichText::new(theme::inr(monthly * 12, false)).monospace());
            ui.label(theme::muted(format!(
                "a year, from {} recurring",
                listed.len()
            )));
            if hidden_lapsed > 0
                && ui
                    .add(Button::ghost(format!("+ {hidden_lapsed} lapsed")).small())
                    .on_hover_text("Show the charges that stopped")
                    .clicked()
            {
                unhide = true;
            }
        },
        |ui| {
            let Tab::Group(g) = s.tab.clone() else {
                return;
            };
            if s.confirm_delete {
                if ui.add(Button::new("Keep group")).clicked() {
                    s.confirm_delete = false;
                }
                if ui
                    .add(Button::new(format!("Delete {g} for good")).tint(Tint::Danger))
                    .clicked()
                {
                    let n = g.clone();
                    s.change(move |st| st.delete_rec_group(&n).map_err(|e| e.to_string()));
                    s.tab = Tab::All;
                    s.confirm_delete = false;
                }
                ui.label(theme::muted(
                    "Its charges become ungrouped. Rules that point here go too.",
                ));
            } else if let Some(mut name) = s.rename.take() {
                let mut keep = true;
                let r = ui.add(Input::new(&mut name).width(180.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.add(Button::new("Cancel")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    keep = false;
                }
                if ui
                    .add_enabled(
                        !name.trim().is_empty(),
                        theme::submit_button(!name.trim().is_empty(), "Rename"),
                    )
                    .clicked()
                    || (enter && !name.trim().is_empty())
                {
                    let (old, new) = (g.clone(), name.clone());
                    let to = new.trim().to_string();
                    s.change_then(
                        move |st| st.rename_rec_group(&old, &new),
                        |s| {
                            s.tab = Tab::Group(to);
                            s.rename = None;
                        },
                    );
                }
                if keep {
                    s.rename = Some(name);
                }
            } else {
                if ui.add(Button::new("Delete group")).clicked() {
                    s.confirm_delete = true;
                }
                if ui.add(Button::new("Rename group")).clicked() {
                    s.rename = Some(g);
                }
            }
        },
    );
    s.show_lapsed |= unhide;
    if let Some(e) = s.error.take() {
        app.error = Some(e);
    }

    if s.rules_open {
        rules_panel(ui, s);
    }

    if listed.is_empty() {
        empty(ui, hidden_lapsed);
        return;
    }
    table(ui, s, &listed, &placed, as_of);
}

fn table(
    ui: &mut egui::Ui,
    s: &mut State,
    listed: &[usize],
    placed: &[Option<(String, bool)>],
    as_of: chrono::NaiveDate,
) {
    use fastframe_ui::Column;
    let columns = [
        Column::new("name", "Merchant").width(190.0),
        Column::new("group", "Group").width(260.0),
        Column::new("category", "Category").width(130.0),
        Column::new("every", "Repeats").width(85.0),
        Column::new("amount", "Usual amount")
            .width(120.0)
            .text_right(),
        Column::new("month", "A month").width(110.0).text_right(),
        Column::new("last", "Last paid").width(110.0),
        Column::new("next", "Next due").width(150.0),
        Column::new("times", "Times")
            .width(60.0)
            .text_right()
            .fill(),
    ];
    let mut assign: Vec<(String, Option<String>)> = Vec::new();
    let mut make_rule: Vec<(String, String)> = Vec::new();
    let groups = s.groups.clone();
    theme::table_rows(
        ui,
        "recurring_table",
        &columns,
        listed.len(),
        ui.available_height().max(160.0),
        Some(48.0),
        |ui, cell| {
            let i = listed[cell.row];
            let x = &s.series[i];
            match cell.column {
                0 => {
                    cell.label(ui, x.merchant.clone());
                }
                1 => {
                    let now = placed[i].as_ref().map(|p| p.0.clone());
                    let by_rule = placed[i].as_ref().is_some_and(|p| p.1);
                    let mut v = now.clone();
                    ui.add(
                        Combobox::new(("rec_group", &x.merchant), &mut v)
                            .placeholder("Ungrouped")
                            .highlight_matches(true)
                            .width(150.0)
                            .items(groups.iter().map(|g| (g.clone(), g.clone())))
                            .cleanable(true)
                            .create(|t| t.trim().to_owned()),
                    );
                    if by_rule {
                        egui::Frame::new()
                            .fill(theme::ACTIVE)
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| ui.label(RichText::new("By rule").size(12.0)))
                            .response
                            .on_hover_text(
                                "An auto-sort rule put it here. Pick a group to override the rule.",
                            );
                    } else if let Some(g) = &now
                        && ui
                            .add(Button::ghost("Make rule").small())
                            .on_hover_text(format!(
                                "From now on, put every charge from {} in {g} by rule",
                                x.merchant
                            ))
                            .clicked()
                    {
                        make_rule.push((x.merchant.clone(), g.clone()));
                    }
                    if v.as_deref() == Some("") {
                        v = None;
                    }
                    if v != now {
                        assign.push((x.merchant.clone(), v));
                    }
                }
                2 => match x.category.as_deref() {
                    Some(c) => {
                        cell.label(ui, c);
                    }
                    None => {
                        cell.label(ui, theme::muted("Uncategorized"))
                            .on_hover_text("No pattern gives this charge a category yet");
                    }
                },
                3 => {
                    cell.label(ui, x.cadence.name());
                }
                4 => {
                    cell.label(ui, theme::num(theme::inr(x.amount, false), None));
                }
                5 => {
                    cell.label(
                        ui,
                        theme::num(theme::inr(x.per_month(), false), Some(theme::MUTED)),
                    );
                }
                6 => {
                    cell.label(ui, x.last.format("%d %b %Y").to_string());
                }
                7 => {
                    if x.active {
                        let due = x.next.format("%d %b %Y").to_string();
                        cell.label(
                            ui,
                            if x.next < as_of {
                                format!("{due} (overdue)")
                            } else {
                                due
                            },
                        );
                    } else {
                        cell.label(
                            ui,
                            theme::muted(format!("Lapsed, was due {}", x.next.format("%d %b"))),
                        );
                    }
                }
                _ => {
                    cell.label(ui, theme::num(x.count.to_string(), Some(theme::MUTED)));
                }
            }
        },
    );
    for (merchant, group) in make_rule {
        // The rule takes over from the hand pick, so the charge shows as sorted by rule.
        s.change(move |st| {
            st.add_rec_rule(&group, RuleField::Merchant, &merchant)?;
            st.set_rec_assign(&merchant, None)
        });
    }
    for (merchant, group) in assign {
        s.change(move |st| st.set_rec_assign(&merchant, group.as_deref()));
    }
}

/// Inline, under the tabs: the rules in the order they are tried, and a row to add one.
fn rules_panel(ui: &mut egui::Ui, s: &mut State) {
    ui.add_space(6.0);
    theme::card(ui, |ui| {
        ui.label(RichText::new("Auto-sort rules").strong());
        ui.label(theme::muted("A rule puts matching charges in a group. The first rule that matches wins. A group you pick by hand always wins over a rule.").size(12.0));
        ui.add_space(4.0);
        if s.rules.is_empty() {
            ui.label(theme::muted(
                "No rules yet. For example: Merchant contains netflix, put in Subscriptions.",
            ));
        }
        let (mut up, mut down, mut del, mut edit) = (None, None, None, None);
        for r in &s.rules {
            let matches = s.series.iter().filter(|x| r.matches(x)).count();
            ui.horizontal(|ui| {
                ui.label(format!("{} \"{}\"", r.field.label(), r.value));
                ui.label(theme::muted("put in"));
                ui.label(RichText::new(&r.group).strong());
                ui.label(theme::muted(format!("matches {matches} now")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(Button::new(icon::TRASH).small())
                        .on_hover_text("Delete this rule")
                        .clicked()
                    {
                        del = Some(r.id);
                    }
                    if ui
                        .add(Button::new(icon::ARROW_FAT_DOWN).small())
                        .on_hover_text("Try it later")
                        .clicked()
                    {
                        down = Some(r.id);
                    }
                    if ui
                        .add(Button::new(icon::ARROW_FAT_UP).small())
                        .on_hover_text("Try it earlier")
                        .clicked()
                    {
                        up = Some(r.id);
                    }
                    if ui
                        .add(Button::new("Edit").small())
                        .on_hover_text("Change this rule")
                        .clicked()
                    {
                        edit = Some(r.clone());
                    }
                });
            });
        }
        if let Some(r) = edit {
            (s.rule_edit, s.rule_field, s.rule_value, s.rule_group) =
                (Some(r.id), r.field, r.value, Some(r.group));
        }
        if let Some(id) = up.or(down) {
            let up = up.is_some();
            s.change(move |st| st.move_rec_rule(id, up).map_err(|e| e.to_string()));
        }
        if let Some(id) = del {
            if s.rule_edit == Some(id) {
                s.rule_edit = None;
            }
            s.change(move |st| st.delete_rec_rule(id).map_err(|e| e.to_string()));
        }
        ui.add_space(6.0);
        let mut add = false;
        ui.horizontal_wrapped(|ui| {
            let mut field = Some(s.rule_field);
            ui.add(
                Combobox::new("rule_field", &mut field)
                    .width(200.0)
                    .items(RuleField::ALL.map(|f| (f, f.label()))),
            );
            if let Some(f) = field {
                if f != s.rule_field {
                    s.rule_value.clear();
                }
                s.rule_field = f;
            }
            if s.rule_field == RuleField::Cadence {
                let mut c = Cadence::parse(&s.rule_value);
                ui.add(
                    Combobox::new("rule_cadence", &mut c)
                        .placeholder("Choose")
                        .width(140.0)
                        .items(Cadence::ALL.map(|c| (c, c.name()))),
                );
                s.rule_value = c.map(|c| c.name().to_string()).unwrap_or_default();
            } else {
                ui.add(
                    Input::new(&mut s.rule_value)
                        .placeholder(if s.rule_field == RuleField::AmountOver {
                            "500"
                        } else {
                            "netflix"
                        })
                        .width(160.0),
                );
            }
            ui.label(theme::muted("put in"));
            let mut g = s.rule_group.clone();
            ui.add(
                Combobox::new("rule_group", &mut g)
                    .placeholder("Group")
                    .highlight_matches(true)
                    .width(200.0)
                    .items(s.groups.iter().map(|g| (g.clone(), g.clone())))
                    .create(|t| t.trim().to_owned()),
            );
            s.rule_group = g.filter(|g| !g.is_empty());
            let ready = s.rule_group.is_some() && !s.rule_value.trim().is_empty();
            let label = if s.rule_edit.is_some() {
                "Save rule"
            } else {
                "Add rule"
            };
            add = if ready {
                ui.add(theme::primary_button(label)).clicked()
            } else {
                ui.add_enabled(false, Button::new(label))
                    .on_disabled_hover_text("Fill in the value and the group")
                    .clicked()
            };
            if s.rule_edit.is_some() && ui.add(Button::new("Cancel")).clicked() {
                s.rule_edit = None;
                s.rule_value.clear();
            }
        });
        if add {
            let (f, v, g) = (
                s.rule_field,
                s.rule_value.clone(),
                s.rule_group.clone().unwrap_or_default(),
            );
            let editing = s.rule_edit;
            s.change_then(
                move |st| match editing {
                    Some(id) => st.update_rec_rule(id, &g, f, &v),
                    None => st.add_rec_rule(&g, f, &v).map(|_| ()),
                },
                |s| {
                    s.rule_value.clear();
                    s.rule_edit = None;
                },
            );
        }
    });
    ui.add_space(6.0);
}
