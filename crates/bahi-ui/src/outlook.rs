//! Charges that repeat, and where the balance goes if the recent average carries on.

use crate::{App, theme};
use bahi_core::reports;
use chrono::Datelike;
use eframe::egui::{self, RichText};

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
        use fastframe_ui::Column;
        let columns = [
            Column::new("merchant", "Merchant").width(220.0),
            Column::new("amount", "Usual amount")
                .width(130.0)
                .text_right(),
            Column::new("last", "Last charged").width(130.0),
            Column::new("next", "Next expected").width(130.0),
        ];
        theme::table(ui, "recurring", &columns, rec.len(), 200.0, |ui, cell| {
            let r = &rec[cell.row];
            match cell.column {
                0 => cell.label(ui, r.merchant.clone()),
                1 => cell.label(ui, theme::num(theme::inr(r.amount, false), None)),
                2 => cell.label(ui, r.last_date.format("%d %b %Y").to_string()),
                _ => cell.label(ui, r.next_expected.format("%d %b %Y").to_string()),
            };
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
    use fastframe_ui::Column;
    let columns = [
        Column::new("month", "Month").width(140.0),
        Column::new("balance", "Expected balance")
            .width(170.0)
            .text_right()
            .fill(),
    ];
    theme::table(
        ui,
        "balances",
        &columns,
        p.balances.len(),
        400.0,
        |ui, cell| {
            let (d, b) = p.balances[cell.row];
            match cell.column {
                0 => cell.label(ui, format!("{} {}", d.format("%b"), d.year())),
                _ => cell.label(
                    ui,
                    theme::num(theme::inr(b, false), (b < 0).then_some(theme::WARN)),
                ),
            };
        },
    );
}
