//! Import statements and manage accounts.

use crate::{App, JobState, theme};
use eframe::egui::{self, RichText, Sense, Stroke, StrokeKind, vec2};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(6.0);
    drop_zone(app, ui);
    jobs(app, ui);
    ui.add_space(10.0);
    if let Some(d) = app.data.as_of {
        ui.label(theme::muted(format!(
            "Statements run to {}",
            d.format("%d %b %Y")
        )));
        ui.add_space(4.0);
    }
    table(app, ui);
}

fn drop_zone(app: &mut App, ui: &mut egui::Ui) {
    let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let stroke = Stroke::new(
        1.0,
        if hovering {
            theme::EMBER
        } else {
            theme::ACTIVE
        },
    );
    ui.painter()
        .rect(rect, 6.0, theme::SUNK, stroke, StrokeKind::Inside);
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(16.0, 12.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    inner.vertical(|ui| {
        ui.label("Drop PDF or TXT statements here");
        ui.label(theme::muted("HDFC, Axis and IDFC First. A password is asked only for locked files and is not saved.").size(12.0));
    });
    inner.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui.add(theme::primary_button("Choose files")).clicked() {
            app.pick_files(ui.ctx());
        }
    });
}

fn jobs(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let mut retry = None;
    let mut clear = false;
    if !app.jobs.is_empty() {
        theme::section(ui, "Imports");
    }
    for job in &mut app.jobs {
        let name = job
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).monospace());
            match &job.state {
                JobState::Reading => {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(theme::muted("Reading"));
                }
                JobState::NeedsPassword | JobState::WrongPassword => {
                    let wrong = matches!(job.state, JobState::WrongPassword);
                    ui.label(RichText::new(if wrong { "Wrong password" } else { "Needs a password" }).color(theme::WARN));
                    let edit = ui.add(fastframe_ui::Input::new(&mut job.password).password().placeholder("Password").width(160.0));
                    let go = ui.add_enabled(!job.password.is_empty(), theme::submit_button(!job.password.is_empty(), "Open")).clicked();
                    if go || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !job.password.is_empty()) {
                        retry = Some(job.id);
                    }
                    if !wrong {
                        edit.request_focus();
                    }
                }
                JobState::Failed(e) => {
                    ui.label(RichText::new(format!("Could not import: {e}")).color(theme::WARN));
                }
                JobState::Done { bank, rows, added, skipped } => {
                    ui.label(format!("{}: {added} new rows", bank.name()));
                    ui.label(theme::muted(format!("{skipped} already stored, {rows} read, every row matches the bank's balances")));
                }
            }
        });
    }
    if app
        .jobs
        .iter()
        .any(|j| matches!(j.state, JobState::Done { .. } | JobState::Failed(_)))
        && ui.small_button("Clear list").clicked()
    {
        clear = true;
    }
    if let Some(id) = retry {
        app.retry_job(&ctx, id);
    }
    if clear {
        app.jobs
            .retain(|j| !matches!(j.state, JobState::Done { .. } | JobState::Failed(_)));
    }
}

fn table(app: &mut App, ui: &mut egui::Ui) {
    if app.data.accounts.is_empty() {
        ui.add_space(24.0);
        ui.label("No accounts yet.");
        ui.label(theme::muted("Import a statement and its bank and customer ID make an account. A monthly and a yearly statement can overlap: rows already stored are skipped."));
        return;
    }
    theme::section(ui, "Your accounts");
    let mut label_change: Option<(i64, String)> = None;
    use fastframe_ui::Column;
    let columns = [
        Column::new("bank", "Bank").width(130.0),
        Column::new("customer", "Customer ID").width(110.0),
        Column::new("number", "Account number").width(150.0),
        Column::new("label", "Label").width(190.0),
        Column::new("rows", "Rows").width(60.0).text_right(),
        Column::new("covers", "Covers").width(240.0),
        Column::new("balance", "Latest balance")
            .width(140.0)
            .text_right()
            .fill(),
    ];
    let accounts = &app.data.accounts;
    theme::table_rows(
        ui,
        "accounts",
        &columns,
        accounts.len(),
        400.0,
        Some(38.0),
        |ui, cell| {
            let a = &accounts[cell.row];
            match cell.column {
                0 => {
                    cell.label(ui, a.account.bank.name());
                }
                1 => {
                    cell.label(ui, theme::num(a.account.customer_id.clone(), None));
                }
                2 => {
                    cell.label(ui, theme::num(a.account.account_no.clone(), None));
                }
                3 => {
                    let mut text = a.account.label.clone();
                    if ui
                        .add(
                            fastframe_ui::Input::new(&mut text)
                                .placeholder("Add a label")
                                .width(170.0),
                        )
                        .lost_focus()
                        && text != a.account.label
                    {
                        label_change = Some((a.account.id, text));
                    }
                }
                4 => {
                    cell.label(ui, theme::num(a.rows.to_string(), None));
                }
                5 => {
                    if let (Some(f), Some(t)) = (a.from, a.to) {
                        cell.label(
                            ui,
                            format!("{} to {}", f.format("%d %b %Y"), t.format("%d %b %Y")),
                        );
                    }
                }
                _ => {
                    cell.label(
                        ui,
                        theme::num(
                            a.balance.map_or(String::new(), |b| theme::inr(b, false)),
                            None,
                        ),
                    );
                }
            }
        },
    );
    if let Some((id, text)) = label_change {
        app.change("Saving the label", move |s| {
            s.set_label(id, text.trim())
                .map(|_| "Label saved".into())
                .map_err(|e| e.to_string())
        });
    }
}
