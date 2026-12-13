//! Export and backup window. Files are made on a worker thread, after the user picks a name, so
//! the window never freezes. Restore reads the file on that thread and applies it on this one,
//! because the database belongs to the app.

use crate::{App, theme};
use bahi_core::{
    backup::{self, Backup},
    export::{self, Fonts, Input, Report, csv, html, pdf},
};
use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, RichText};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

const FONTS: Fonts<'static> = Fonts {
    regular: include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    bold: include_bytes!("../assets/fonts/SpaceGrotesk-Bold.ttf"),
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pdf,
    Html,
    Csv,
    Data,
    Backup,
}

impl Kind {
    fn file(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Kind::Pdf => ("bahi_report.pdf", "PDF report", "pdf"),
            Kind::Html => ("bahi_report.html", "HTML report", "html"),
            Kind::Csv => ("bahi_expenses.csv", "Expenses", "csv"),
            Kind::Data => ("bahi_data.toml", "Data", "toml"),
            Kind::Backup => (backup::FILE_NAME, "Backup", "toml"),
        }
    }
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    /// `None` is all time.
    year: Option<i32>,
    /// What the worker threads report back. Shown in the window.
    message: Arc<Mutex<Option<(bool, String)>>>,
    /// A backup file the user chose to restore.
    restore: Arc<Mutex<Option<PathBuf>>>,
}

impl State {
    /// Dev only: `open` shows the window at start, for screenshots (`BAHI_EXPORT=1`).
    pub fn new(open: bool) -> State {
        State {
            open,
            ..Default::default()
        }
    }
}

fn today() -> NaiveDate {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i32;
    NaiveDate::from_num_days_from_ce_opt(719_163 + days).unwrap_or_default()
}

impl App {
    /// Apply a restore the user picked. Called every frame.
    pub fn take_restore(&mut self) {
        let Some(path) = self.export.restore.lock().unwrap().take() else {
            return;
        };
        self.restore_file(&path);
    }

    pub fn restore_file(&mut self, path: &std::path::Path) {
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|t| Backup::from_toml(&t));
        let backup = match read {
            Ok(b) => b,
            Err(e) => {
                let e = format!("Restore failed: {e}");
                *self.export.message.lock().unwrap() = Some((false, e.clone()));
                self.export.open = true;
                self.error = Some(e);
                return;
            }
        };
        let message = self.export.message.clone();
        self.run(
            "Restoring the backup",
            move |s| {
                let result = s.restore(&backup).map(|r| {
                    format!(
                        "Restored {} accounts. Added {} rows ({} were already here), {} patterns and {} rules.",
                        r.accounts, r.added, r.skipped, r.patterns_added, r.rules_added
                    )
                });
                let result = result.map_err(|e| format!("Restore failed: {e}"));
                *message.lock().unwrap() = Some(match &result {
                    Ok(m) => (true, m.clone()),
                    Err(e) => (false, e.clone()),
                });
                result
            },
            |app, _| app.export.open = true,
        );
    }

    fn save(&self, ctx: &egui::Context, kind: Kind) {
        let (name, label, ext) = kind.file();
        let msg = self.export.message.clone();
        let (accounts, txs, patterns, rules, categories) = (
            self.data
                .accounts
                .iter()
                .map(|a| a.account.clone())
                .collect::<Vec<_>>(),
            self.data.txs.clone(),
            self.data.patterns.clone(),
            self.data.rules.clone(),
            self.data
                .categories
                .iter()
                .map(|c| c.0.clone())
                .collect::<Vec<_>>(),
        );
        let tag_colors = self.data.tag_colors.clone();
        let (account, exclude) = (self.account, self.options().exclude);
        let range = self.export.year.and_then(|y| {
            Some((
                NaiveDate::from_ymd_opt(y, 1, 1)?,
                NaiveDate::from_ymd_opt(y, 12, 31)?,
            ))
        });
        let (ctx, db_path) = (ctx.clone(), self.db_path.clone());
        std::thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .set_file_name(name)
                .add_filter(label, &[ext])
                .save_file()
            else {
                return;
            };
            let input = Input {
                accounts: &accounts,
                txs: &txs,
                patterns: &patterns,
                rules: &rules,
                categories: &categories,
                tag_colors: &tag_colors,
                exclude,
                account,
                range,
                today: today(),
            };
            let made: Result<Vec<u8>, String> = match kind {
                Kind::Pdf => pdf::render(&Report::build(&input), &FONTS),
                Kind::Html => Ok(html::render(&Report::build(&input), &FONTS).into_bytes()),
                Kind::Csv => Ok(csv::expenses(&Report::build(&input)).into_bytes()),
                Kind::Data => export::data_toml(&input).map(String::into_bytes),
                // A backup holds everything, so it reads the database itself.
                Kind::Backup => bahi_core::store::Store::open(&db_path)
                    .map_err(|e| e.to_string())
                    .and_then(|s| s.backup(today()))
                    .and_then(|b| b.to_toml())
                    .map(String::into_bytes),
            };
            let result = made
                .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
                .map(|()| format!("Saved {}", path.display()));
            let at = fastframe_ui::NotificationPlacement::BottomRight;
            let (ok, text) = match result {
                Ok(m) => (true, m),
                Err(e) => (false, format!("Could not save {label}: {e}")),
            };
            let toast = if ok {
                fastframe_ui::Notification::success(text.clone())
            } else {
                fastframe_ui::Notification::error(text.clone())
            };
            fastframe_ui::Notifications::push(&ctx, toast.placement(at));
            *msg.lock().unwrap() = Some((ok, text));
            ctx.request_repaint();
        });
    }

    fn pick_restore(&self, ctx: &egui::Context) {
        let (slot, ctx) = (self.export.restore.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(f) = rfd::FileDialog::new()
                .add_filter("Bahi backup", &["toml"])
                .pick_file()
            {
                *slot.lock().unwrap() = Some(f);
                ctx.request_repaint();
            }
        });
    }

    pub fn export_window(&mut self, ctx: &egui::Context) {
        if !self.export.open {
            return;
        }
        let mut years: Vec<i32> = self.data.txs.iter().map(|t| t.txn.date.year()).collect();
        years.sort_unstable_by(|a, b| b.cmp(a));
        years.dedup();
        let scope = self
            .account
            .and_then(|id| self.data.accounts.iter().find(|a| a.account.id == id))
            .map_or("all accounts".to_string(), |a| {
                crate::data::account_name(&a.account)
            });
        let mut open = true;
        fastframe_ui::Dialog::new("export")
            .title("Export and backup")
            .width(460.0)
            .centered()
            .show(ctx, &mut open, |ui| {
                theme::section(ui, "Reports");
                ui.horizontal(|ui| {
                    ui.label("Account");
                    let items: Vec<_> = self
                        .data
                        .accounts
                        .iter()
                        .map(|a| (a.account.id, crate::data::account_name(&a.account)))
                        .collect();
                    theme::dropdown(ui, "export_account", &mut self.account, "All accounts", 240.0, items);
                });
                ui.add(
                    fastframe_ui::Toggle::new(&mut self.include_transfers, "Count transfers")
                        .style(&fastframe_ui::toggle_styles::Checkbox),
                );
                ui.horizontal(|ui| {
                    ui.label("Period");
                    let items: Vec<_> = years.iter().map(|y| (*y, y.to_string())).collect();
                    theme::dropdown(ui, "export_period", &mut self.export.year, "All time", 140.0, items);
                });
                ui.label(theme::muted(format!(
                    "Covers {scope}. Transfers are {}.",
                    if self.include_transfers { "counted" } else { "left out" }
                )));
                ui.add_space(6.0);
                let empty = self.data.accounts.is_empty();
                ui.add_enabled_ui(!empty, |ui| {
                    for (kind, text, hint) in [
                        (Kind::Pdf, "PDF report", "Summary, a pie chart and the expense list for each account."),
                        (Kind::Html, "HTML report", "One web page with a tab for each account. It needs no network."),
                        (Kind::Csv, "Expenses as CSV", "One row per expense, for a spreadsheet."),
                        (Kind::Data, "Data as TOML", "Accounts, patterns and every row, with merchant and category."),
                    ] {
                        if ui.add(fastframe_ui::Button::new(text)).on_hover_text(hint).clicked() {
                            self.save(ctx, kind);
                        }
                        ui.label(theme::muted(hint));
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(8.0);
                theme::section(ui, "Backup");
                ui.label(theme::muted(
                    "A backup holds every account, row and pattern. Restore it on a new install to get everything back. It has no passwords, but it has full account numbers, so keep it private.",
                ));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!empty, fastframe_ui::Button::new("Create backup")).clicked() {
                        self.save(ctx, Kind::Backup);
                    }
                    if ui.add(fastframe_ui::Button::new("Restore from backup")).clicked() {
                        self.pick_restore(ctx);
                    }
                });
                if let Some((ok, m)) = self.export.message.lock().unwrap().clone() {
                    ui.add_space(8.0);
                    let color = if ok { theme::CREDIT } else { theme::WARN };
                    ui.label(RichText::new(m).color(color));
                }
            });
        self.export.open = open;
    }
}
