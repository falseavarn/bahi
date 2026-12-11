//! Import statements and manage accounts.

use crate::{App, JobState, theme};
use eframe::egui::{self, RichText, Sense, Stroke, StrokeKind, vec2};
use egui_extras::{Column, TableBuilder};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Accounts");
    ui.add_space(6.0);
    drop_zone(app, ui);
    jobs(app, ui);
    ui.add_space(10.0);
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
                    let edit = ui.add(egui::TextEdit::singleline(&mut job.password).password(true).hint_text("Password").desired_width(160.0));
                    let go = ui.add_enabled(!job.password.is_empty(), theme::primary_button("Open")).clicked();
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
    TableBuilder::new(ui)
        .striped(true)
        .column(Column::exact(130.0))
        .column(Column::exact(110.0))
        .column(Column::exact(150.0))
        .column(Column::exact(180.0))
        .column(Column::exact(60.0))
        .column(Column::exact(190.0))
        .column(Column::remainder())
        .header(22.0, |mut h| {
            for t in [
                "Bank",
                "Customer ID",
                "Account number",
                "Label",
                "Rows",
                "Covers",
                "Latest balance",
            ] {
                h.col(|ui| {
                    ui.label(theme::muted(t));
                });
            }
        })
        .body(|body| {
            body.rows(26.0, app.data.accounts.len(), |mut row| {
                let a = &app.data.accounts[row.index()];
                row.col(|ui| {
                    ui.label(a.account.bank.name());
                });
                row.col(|ui| {
                    ui.label(RichText::new(&a.account.customer_id).monospace());
                });
                row.col(|ui| {
                    ui.label(RichText::new(&a.account.account_no).monospace());
                });
                row.col(|ui| {
                    let mut text = a.account.label.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut text)
                                .hint_text("Add a label")
                                .desired_width(160.0),
                        )
                        .lost_focus()
                        && text != a.account.label
                    {
                        label_change = Some((a.account.id, text));
                    }
                });
                row.col(|ui| {
                    ui.label(RichText::new(a.rows.to_string()).monospace());
                });
                row.col(|ui| {
                    if let (Some(f), Some(t)) = (a.from, a.to) {
                        ui.label(format!(
                            "{} to {}",
                            f.format("%d %b %Y"),
                            t.format("%d %b %Y")
                        ));
                    }
                });
                row.col(|ui| {
                    ui.label(
                        RichText::new(a.balance.map_or(String::new(), |b| theme::inr(b, false)))
                            .monospace(),
                    );
                });
            });
        });
    if let Some((id, text)) = label_change {
        if let Err(e) = app.store.set_label(id, text.trim()) {
            app.error = Some(e.to_string());
        }
        app.reload();
    }
}
