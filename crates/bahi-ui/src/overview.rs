//! Spending and income by period, where it went, and where this month and the year are heading.

use crate::{App, theme};
use bahi_core::reports::{self, Bucket, Period};
use chrono::{Datelike, Duration, NaiveDate};
use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, vec2};
use egui_extras::{Column, Size, StripBuilder, TableBuilder};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
    Last12,
    FinancialYear,
    All,
}

pub struct State {
    period: Period,
    range: Range,
}

impl Default for State {
    fn default() -> Self {
        State {
            period: Period::Month,
            range: Range::Last12,
        }
    }
}

const BAR: Color32 = Color32::from_rgb(0x3F, 0x3F, 0x46);
const MAX_BARS: usize = 90;

fn label(d: NaiveDate, p: Period) -> String {
    match p {
        Period::Day => d.format("%d %b %Y").to_string(),
        Period::Week => format!("Week of {}", d.format("%d %b %Y")),
        Period::Month => d.format("%b %Y").to_string(),
        Period::Year => d.year().to_string(),
        Period::FinancialYear => format!("FY {}-{:02}", d.year(), (d.year() + 1) % 100),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Overview");
    let Some(as_of) = app.data.as_of else {
        ui.add_space(24.0);
        ui.label("Nothing to show yet.");
        ui.label(theme::muted(
            "Import a statement on the Accounts screen (Ctrl+5).",
        ));
        return;
    };
    ui.horizontal(|ui| {
        for (p, name) in [
            (Period::Day, "Day"),
            (Period::Week, "Week"),
            (Period::Month, "Month"),
            (Period::Year, "Year"),
            (Period::FinancialYear, "Financial year"),
        ] {
            ui.selectable_value(&mut app.overview.period, p, name);
        }
        ui.add_space(12.0);
        egui::ComboBox::from_id_salt("range")
            .selected_text(match app.overview.range {
                Range::Last12 => "Last 12 months",
                Range::FinancialYear => "This financial year",
                Range::All => "Everything",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.overview.range, Range::Last12, "Last 12 months");
                ui.selectable_value(
                    &mut app.overview.range,
                    Range::FinancialYear,
                    "This financial year",
                );
                ui.selectable_value(&mut app.overview.range, Range::All, "Everything");
            });
    });
    let from = match app.overview.range {
        Range::Last12 => as_of - Duration::days(365),
        Range::FinancialYear => reports::bucket_start(as_of, Period::FinancialYear),
        Range::All => NaiveDate::MIN,
    };
    let opts = app.options();
    let all_rows = app.data.rows(app.account);
    let rows: Vec<_> = all_rows
        .iter()
        .filter(|r| r.date >= from)
        .cloned()
        .collect();
    let buckets = reports::breakdown(&rows, &opts, app.overview.period);
    let period = app.overview.period;

    StripBuilder::new(ui)
        .size(Size::remainder())
        .size(Size::exact(330.0))
        .horizontal(|mut strip| {
            strip.cell(|ui| {
                chart(ui, &buckets, period);
                ui.add_space(6.0);
                let (spent, income): (i64, i64) = buckets
                    .iter()
                    .fold((0, 0), |a, b| (a.0 + b.spent, a.1 + b.income));
                ui.horizontal(|ui| {
                    for (name, v, signed) in [
                        ("Spent", spent, false),
                        ("Income", income, false),
                        ("Net", income - spent, true),
                    ] {
                        ui.label(theme::muted(name));
                        ui.label(RichText::new(theme::inr(v, signed)).monospace());
                        ui.add_space(14.0);
                    }
                });
                ui.add_space(4.0);
                buckets_table(ui, &buckets, period);
            });
            strip.cell(|ui| {
                ui.add_space(4.0);
                categories(ui, &rows, &opts, from, as_of);
                projections(ui, &all_rows, &opts, as_of);
            });
        });
}

fn chart(ui: &mut egui::Ui, buckets: &[Bucket], period: Period) {
    let shown = &buckets[buckets.len().saturating_sub(MAX_BARS)..];
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, theme::SUNK);
    if shown.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No rows in this range",
            FontId::proportional(14.0),
            theme::MUTED,
        );
        return;
    }
    let max = shown
        .iter()
        .map(|b| b.spent.max(b.income))
        .max()
        .unwrap_or(1)
        .max(1);
    let (pad_x, top, bottom) = (12.0, 22.0, 20.0);
    let plot =
        egui::Rect::from_min_max(rect.min + vec2(pad_x, top), rect.max - vec2(pad_x, bottom));
    let slot = plot.width() / shown.len() as f32;
    let hover = resp
        .hover_pos()
        .filter(|p| plot.expand2(vec2(0.0, 20.0)).contains(*p))
        .map(|p| (((p.x - plot.left()) / slot) as usize).min(shown.len() - 1));
    for (i, b) in shown.iter().enumerate() {
        let x = plot.left() + slot * i as f32;
        let w = (slot * 0.72).max(1.0);
        let h = b.spent as f32 / max as f32 * plot.height();
        let bar = egui::Rect::from_min_size(
            egui::pos2(x + (slot - w) / 2.0, plot.bottom() - h),
            vec2(w, h),
        );
        painter.rect_filled(bar, 1.0, if hover == Some(i) { theme::EMBER } else { BAR });
        let y = plot.bottom() - b.income as f32 / max as f32 * plot.height();
        painter.line_segment(
            [
                egui::pos2(x + (slot - w) / 2.0, y),
                egui::pos2(x + (slot + w) / 2.0, y),
            ],
            egui::Stroke::new(2.0, theme::CREDIT),
        );
    }
    painter.text(
        rect.left_top() + vec2(pad_x, 4.0),
        Align2::LEFT_TOP,
        format!("{} high", theme::inr(max, false)),
        FontId::proportional(12.0),
        theme::MUTED,
    );
    painter.text(
        egui::pos2(plot.left(), rect.bottom() - 4.0),
        Align2::LEFT_BOTTOM,
        label(shown[0].start, period),
        FontId::proportional(12.0),
        theme::MUTED,
    );
    painter.text(
        egui::pos2(plot.right(), rect.bottom() - 4.0),
        Align2::RIGHT_BOTTOM,
        label(shown[shown.len() - 1].start, period),
        FontId::proportional(12.0),
        theme::MUTED,
    );
    painter.text(
        rect.right_top() + vec2(-pad_x, 4.0),
        Align2::RIGHT_TOP,
        "bars spent, green marks income",
        FontId::proportional(12.0),
        theme::MUTED,
    );
    if let Some(i) = hover {
        let b = &shown[i];
        resp.on_hover_ui_at_pointer(|ui| {
            ui.label(label(b.start, period));
            ui.label(RichText::new(format!("Spent   {}", theme::inr(b.spent, false))).monospace());
            ui.label(RichText::new(format!("Income  {}", theme::inr(b.income, false))).monospace());
            ui.label(RichText::new(format!("Net     {}", theme::inr(b.net(), true))).monospace());
        });
    }
}

fn buckets_table(ui: &mut egui::Ui, buckets: &[Bucket], period: Period) {
    // Fixed 570 px of columns was wider than the left pane at small window sizes, and the right
    // pane did not come back after a resize. Size the columns from the width we have instead.
    let money = ((ui.available_width() - 110.0 - 44.0) / 3.0).clamp(60.0, 140.0);
    TableBuilder::new(ui)
        .striped(true)
        .column(Column::exact(110.0).clip(true))
        .column(Column::exact(money).clip(true))
        .column(Column::exact(money).clip(true))
        .column(Column::exact(money).clip(true))
        .column(Column::remainder().clip(true))
        .header(22.0, |mut h| {
            for (i, t) in ["Period", "Spent", "Income", "Net", "Rows"]
                .into_iter()
                .enumerate()
            {
                h.col(|ui| {
                    ui.with_layout(
                        if i == 0 {
                            egui::Layout::left_to_right(egui::Align::Center)
                        } else {
                            egui::Layout::right_to_left(egui::Align::Center)
                        },
                        |ui| ui.label(theme::muted(t)),
                    );
                });
            }
        })
        .body(|body| {
            body.rows(22.0, buckets.len(), |mut row| {
                let b = &buckets[buckets.len() - 1 - row.index()];
                row.col(|ui| {
                    ui.label(label(b.start, period));
                });
                for (v, signed) in [(b.spent, false), (b.income, false), (b.net(), true)] {
                    row.col(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let t = RichText::new(theme::inr(v, signed)).monospace();
                            ui.label(if signed && v > 0 {
                                t.color(theme::CREDIT)
                            } else {
                                t
                            });
                        });
                    });
                }
                row.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(b.count.to_string())
                                .monospace()
                                .color(theme::MUTED),
                        )
                    });
                });
            });
        });
}

fn categories(
    ui: &mut egui::Ui,
    rows: &[reports::Row],
    opts: &reports::Options,
    from: NaiveDate,
    to: NaiveDate,
) {
    theme::section(ui, "Where it went");
    // Net credit categories (refunds, loan payouts) are not spending, so they are left out here.
    let cats: Vec<_> = reports::by_category(rows, opts, from, to)
        .into_iter()
        .filter(|c| c.spent > 0)
        .collect();
    let total: i64 = cats.iter().map(|c| c.spent.max(0)).sum();
    if total == 0 {
        ui.label(theme::muted("No spending in this range."));
        return;
    }
    for c in cats.iter().take(12) {
        ui.horizontal(|ui| {
            ui.label(&c.name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    theme::muted(format!("{:.0}%", c.spent as f64 / total as f64 * 100.0))
                        .size(12.0),
                );
                ui.label(RichText::new(theme::inr(c.spent, false)).monospace());
            });
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
        ui.painter().rect_filled(r, 1.0, theme::ACTIVE);
        let w = (c.spent.max(0) as f32 / cats[0].spent.max(1) as f32) * r.width();
        ui.painter()
            .rect_filled(egui::Rect::from_min_size(r.min, vec2(w, 3.0)), 1.0, BAR);
    }
    if cats.len() > 12 {
        ui.label(theme::muted(format!("and {} more categories", cats.len() - 12)).size(12.0));
    }
    if cats.iter().any(|c| c.name == "Uncategorized") {
        ui.label(
            theme::muted("Uncategorized rows can get a rule on the Patterns screen.").size(12.0),
        );
    }
}

fn projections(
    ui: &mut egui::Ui,
    rows: &[reports::Row],
    opts: &reports::Options,
    as_of: NaiveDate,
) {
    theme::section(ui, "Heading for");
    let pace = reports::month_pace(rows, opts, as_of);
    ui.label(format!(
        "{} so far in {}",
        theme::inr(pace.spent_so_far, false),
        as_of.format("%B")
    ));
    ui.label(theme::muted(format!(
        "At this pace {} by the end of the month.",
        theme::inr(pace.projected, false)
    )));
    ui.add_space(4.0);
    match reports::year_projection(rows, opts, as_of, 3) {
        Some(y) => {
            ui.label(format!(
                "{} so far in FY {}-{:02}",
                theme::inr(y.spent_so_far, false),
                y.fy_start.year(),
                (y.fy_start.year() + 1) % 100
            ));
            ui.label(theme::muted(format!(
                "About {} by 31 March, using this month's pace and the last 3 full months.",
                theme::inr(y.projected, false)
            )));
        }
        None => {
            ui.label(theme::muted(
                "A financial year projection needs one full month of data.",
            ));
        }
    }
}
