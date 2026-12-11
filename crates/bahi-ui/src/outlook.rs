//! Charges that repeat, and where the balance goes if the recent average carries on.

use crate::{App, theme};
use bahi_core::reports;
use chrono::Datelike;
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

pub struct State {
    avg_months: usize,
    horizon: usize,
}

impl Default for State {
    fn default() -> Self {
        State {
            avg_months: 3,
            horizon: 12,
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Outlook");
    let Some(as_of) = app.data.as_of else {
        ui.add_space(24.0);
        ui.label("Nothing to show yet.");
        ui.label(theme::muted(
            "Import a statement on the Accounts screen (Ctrl+5).",
        ));
        return;
    };
    let opts = app.options();
    let rows = app.data.rows(app.account);

    theme::section(ui, "Charges that repeat");
    let rec = reports::recurring(&rows, &opts, as_of);
    if rec.is_empty() {
        ui.label(theme::muted("None found. A charge counts when one debit of about the same amount lands in each of the last three full months."));
    } else {
        let monthly: i64 = rec.iter().map(|r| r.amount).sum();
        ui.label(format!(
            "About {} a month is already committed.",
            theme::inr(monthly, false)
        ));
        TableBuilder::new(ui)
            .id_salt("recurring")
            .striped(true)
            .max_scroll_height(160.0)
            .column(Column::exact(220.0))
            .column(Column::exact(130.0))
            .column(Column::exact(130.0))
            .column(Column::remainder())
            .header(22.0, |mut h| {
                for t in ["Merchant", "Usual amount", "Last charged", "Next expected"] {
                    h.col(|ui| {
                        ui.label(theme::muted(t));
                    });
                }
            })
            .body(|body| {
                body.rows(22.0, rec.len(), |mut row| {
                    let r = &rec[row.index()];
                    row.col(|ui| {
                        ui.label(&r.merchant);
                    });
                    row.col(|ui| {
                        ui.label(RichText::new(theme::inr(r.amount, false)).monospace());
                    });
                    row.col(|ui| {
                        ui.label(r.last_date.format("%d %b %Y").to_string());
                    });
                    row.col(|ui| {
                        ui.label(r.next_expected.format("%d %b %Y").to_string());
                    });
                });
            });
    }

    theme::section(ui, "If the recent average carries on");
    ui.horizontal(|ui| {
        ui.label(theme::muted("Average of the last"));
        ui.add(
            egui::DragValue::new(&mut app.outlook.avg_months)
                .range(1..=12)
                .suffix(" months"),
        );
        ui.label(theme::muted("Show the next"));
        ui.add(
            egui::DragValue::new(&mut app.outlook.horizon)
                .range(1..=36)
                .suffix(" months"),
        );
    });
    let balance = app.data.balance(app.account);
    let Some(avg) = reports::trailing_average(&rows, &opts, as_of, app.outlook.avg_months) else {
        ui.label(theme::muted("This needs one full month of data."));
        return;
    };
    let Some(p) = reports::balance_projection(
        &rows,
        &opts,
        as_of,
        balance,
        app.outlook.avg_months,
        app.outlook.horizon,
    ) else {
        return;
    };
    ui.horizontal(|ui| {
        for (name, v, signed) in [
            ("Balance now", balance, false),
            ("Income a month", avg.income, false),
            ("Spending a month", avg.spent, false),
            ("Net a month", p.monthly_net, true),
        ] {
            ui.label(theme::muted(name));
            ui.label(RichText::new(theme::inr(v, signed)).monospace());
            ui.add_space(12.0);
        }
    });
    ui.label(match p.runway {
        Some(0) => RichText::new(
            "Spending is higher than income. The balance lasts less than a month at this rate.",
        )
        .color(theme::WARN),
        Some(m) => RichText::new(format!(
            "Spending is higher than income. The balance lasts about {m} months at this rate."
        ))
        .color(theme::WARN),
        None if p.monthly_net >= 0 => theme::muted("Income covers spending, so the balance grows."),
        None => {
            theme::muted("Spending is higher than income and the balance is already below zero.")
        }
    });
    ui.label(theme::muted(format!("Balance now is the latest balance of each account, as of {}. Transfers are left out unless you count them.", as_of.format("%d %b %Y"))).size(12.0));
    TableBuilder::new(ui)
        .id_salt("balances")
        .striped(true)
        .column(Column::exact(140.0))
        .column(Column::exact(160.0))
        .column(Column::remainder())
        .header(22.0, |mut h| {
            for t in ["Month", "Expected balance", ""] {
                h.col(|ui| {
                    ui.label(theme::muted(t));
                });
            }
        })
        .body(|body| {
            body.rows(22.0, p.balances.len(), |mut row| {
                let (d, b) = p.balances[row.index()];
                row.col(|ui| {
                    ui.label(format!("{} {}", d.format("%b"), d.year()));
                });
                row.col(|ui| {
                    let t = RichText::new(theme::inr(b, false)).monospace();
                    ui.label(if b < 0 { t.color(theme::WARN) } else { t });
                });
                row.col(|_| {});
            });
        });
}
