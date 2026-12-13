//! Spending and income by period, where it went, and where this month and the year are heading.

use crate::{App, theme};
use bahi_core::reports::{self, Bucket, Period};
use chrono::{Datelike, Duration, NaiveDate};
use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, vec2};

/// How "Where it went" is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Bars,
    Donut,
    Treemap,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
    Last30,
    ThisMonth,
    Last3,
    Last6,
    Last12,
    FinancialYear,
    All,
    /// The two days picked in `State::custom`.
    Custom,
}

pub struct State {
    period: Period,
    range: Range,
    custom: fastframe_ui::DateRange,
    view: View,
}

impl Default for State {
    fn default() -> Self {
        State {
            period: Period::Month,
            range: Range::Last12,
            custom: Default::default(),
            // Dev only: BAHI_VIEW=donut or treemap.
            view: match std::env::var("BAHI_VIEW").ok().as_deref() {
                Some("donut") => View::Donut,
                Some("treemap") => View::Treemap,
                _ => View::Bars,
            },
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
    let Some(as_of) = app.data.as_of else {
        ui.add_space(24.0);
        ui.label("Nothing to show yet.");
        ui.label(theme::muted(
            "Import a statement on the Accounts screen (Ctrl+6).",
        ));
        return;
    };
    ui.horizontal(|ui| {
        theme::choice(
            ui,
            &mut app.overview.period,
            &[
                (Period::Day, "Day"),
                (Period::Week, "Week"),
                (Period::Month, "Month"),
                (Period::Year, "Year"),
                (Period::FinancialYear, "Financial year"),
            ],
        );
        ui.add_space(12.0);
        let mut range = Some(app.overview.range);
        ui.add(
            fastframe_ui::Combobox::new("range", &mut range)
                .width(180.0)
                .items([
                    (Range::Last30, "Last 30 days"),
                    (Range::ThisMonth, "This month"),
                    (Range::Last3, "Last 3 months"),
                    (Range::Last6, "Last 6 months"),
                    (Range::Last12, "Last 12 months"),
                    (Range::FinancialYear, "This financial year"),
                    (Range::All, "Everything"),
                    (Range::Custom, "Pick dates"),
                ]),
        );
        app.overview.range = range.unwrap_or(app.overview.range);
        if app.overview.range == Range::Custom {
            ui.add(
                fastframe_ui::DatePicker::range(&mut app.overview.custom)
                    .placeholder("From and to")
                    .cleanable(true)
                    .width(260.0),
            );
        }
    });
    let ago = |n: u32| {
        as_of
            .checked_sub_months(chrono::Months::new(n))
            .unwrap_or(NaiveDate::MIN)
    };
    let day = |d: Option<fastframe_ui::Date>| {
        d.and_then(|d| NaiveDate::from_ymd_opt(d.year(), d.month().into(), d.day().into()))
    };
    // `from` and `to` are both included. A range that is not picked yet shows everything.
    let (from, to) = match app.overview.range {
        Range::Last30 => (as_of - Duration::days(29), as_of),
        Range::ThisMonth => (reports::bucket_start(as_of, Period::Month), as_of),
        Range::Last3 => (ago(3), as_of),
        Range::Last6 => (ago(6), as_of),
        Range::Last12 => (as_of - Duration::days(365), as_of),
        Range::FinancialYear => (reports::bucket_start(as_of, Period::FinancialYear), as_of),
        Range::All => (NaiveDate::MIN, as_of),
        Range::Custom => (
            day(app.overview.custom.start).unwrap_or(NaiveDate::MIN),
            day(app.overview.custom.end).unwrap_or(as_of),
        ),
    };
    let opts = app.options();
    let all_rows = app.data.rows(app.account);
    let rows: Vec<_> = all_rows
        .iter()
        .filter(|r| r.date >= from && r.date <= to)
        .cloned()
        .collect();
    let buckets = reports::breakdown(&rows, &opts, app.overview.period);
    let period = app.overview.period;
    let mut view = app.overview.view;

    // The right panel can be dragged wider or narrower. egui remembers the width.
    egui::Panel::right("overview_side")
        .resizable(true)
        .default_size(330.0)
        .size_range(260.0..=760.0)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 12,
            right: 0,
            top: 4,
            bottom: 0,
        }))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("overview_side_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    categories(ui, &rows, &opts, from, to, &mut view);
                    projections(ui, &all_rows, &opts, as_of);
                });
        });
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
    app.overview.view = view;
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
    use fastframe_ui::Column;
    let columns = [
        Column::new("period", "Period").width(110.0),
        Column::new("spent", "Spent").width(130.0).text_right(),
        Column::new("income", "Income").width(130.0).text_right(),
        Column::new("net", "Net").width(130.0).text_right(),
        Column::new("rows", "Rows").width(60.0).text_right().fill(),
    ];
    theme::table(
        ui,
        "overview-buckets",
        &columns,
        buckets.len(),
        ui.available_height().max(120.0),
        |ui, cell| {
            let b = &buckets[buckets.len() - 1 - cell.row];
            match cell.column {
                0 => cell.label(ui, label(b.start, period)),
                1 => cell.label(ui, theme::num(theme::inr(b.spent, false), None)),
                2 => cell.label(ui, theme::num(theme::inr(b.income, false), None)),
                3 => cell.label(
                    ui,
                    theme::num(
                        theme::inr(b.net(), true),
                        (b.net() > 0).then_some(theme::CREDIT),
                    ),
                ),
                _ => cell.label(ui, theme::num(b.count.to_string(), Some(theme::MUTED))),
            };
        },
    );
}

fn categories(
    ui: &mut egui::Ui,
    rows: &[reports::Row],
    opts: &reports::Options,
    from: NaiveDate,
    to: NaiveDate,
    view: &mut View,
) {
    ui.horizontal(|ui| {
        theme::section(ui, "Where it went");
        ui.add_space(8.0);
        theme::choice(
            ui,
            view,
            &[
                (View::Bars, "Bars"),
                (View::Donut, "Donut"),
                (View::Treemap, "Treemap"),
            ],
        );
    });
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
    match view {
        View::Bars => bars(ui, &cats, total),
        View::Donut => donut(ui, &slices(&cats), total),
        View::Treemap => treemap(ui, &slices(&cats), total),
    }
    if cats.iter().any(|c| c.name == "Uncategorized") {
        ui.label(
            theme::muted("Uncategorized rows can get a rule on the Patterns screen.").size(12.0),
        );
    }
}

/// Eight muted hues that sit on the dark ground. Ember leads. "Other" is grey.
const HUES: [Color32; 8] = [
    Color32::from_rgb(0xF4, 0x62, 0x3A),
    Color32::from_rgb(0x4C, 0x9F, 0xD6),
    Color32::from_rgb(0x6F, 0xCF, 0x97),
    Color32::from_rgb(0xE5, 0xB8, 0x4B),
    Color32::from_rgb(0xA3, 0x7B, 0xD9),
    Color32::from_rgb(0xD9, 0x6F, 0xA0),
    Color32::from_rgb(0x4F, 0xC1, 0xB5),
    Color32::from_rgb(0xB0, 0x8B, 0x5C),
];

/// The top eight categories, the rest as one grey "Other".
struct Slice {
    name: String,
    spent: i64,
    color: Color32,
}

fn slices(cats: &[reports::Total]) -> Vec<Slice> {
    let mut v: Vec<Slice> = cats
        .iter()
        .take(HUES.len())
        .enumerate()
        .map(|(i, c)| Slice {
            name: c.name.clone(),
            spent: c.spent,
            color: HUES[i],
        })
        .collect();
    let rest: i64 = cats.iter().skip(HUES.len()).map(|c| c.spent).sum();
    if rest > 0 {
        v.push(Slice {
            name: format!("Other ({})", cats.len() - HUES.len()),
            spent: rest,
            color: Color32::from_rgb(0x52, 0x52, 0x5B),
        });
    }
    v
}

fn pct(spent: i64, total: i64) -> String {
    format!("{:.0}%", spent as f64 / total as f64 * 100.0)
}

fn bars(ui: &mut egui::Ui, cats: &[reports::Total], total: i64) {
    for c in cats.iter().take(12) {
        ui.horizontal(|ui| {
            ui.label(&c.name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(theme::muted(pct(c.spent, total)).size(12.0));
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
}

/// One legend line: dot, name, share and amount.
fn legend_row(ui: &mut egui::Ui, s: &Slice, total: i64) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("\u{25CF}").color(s.color).size(12.0));
        ui.label(&s.name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(theme::muted(pct(s.spent, total)).size(12.0));
            ui.label(RichText::new(theme::inr(s.spent, false)).monospace());
        });
    });
}

fn donut(ui: &mut egui::Ui, slices: &[Slice], total: i64) {
    let side = ui.available_width().min(220.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
    let center = egui::pos2(rect.center().x, rect.center().y);
    let thick = side * 0.17;
    let radius = side / 2.0 - thick / 2.0 - 2.0;
    let hover = resp
        .hover_pos()
        .map(|p| (p - center, (p - center).length()))
        .filter(|(_, d)| (radius - thick / 2.0..=radius + thick / 2.0).contains(d));
    // Angles run clockwise from the top. A small gap keeps neighbours apart.
    let mut start = -std::f32::consts::FRAC_PI_2;
    let mut tip = None;
    for s in slices {
        let sweep = s.spent as f32 / total as f32 * std::f32::consts::TAU;
        let (a0, a1) = (start, start + sweep);
        let gap = if slices.len() > 1 { 0.012 } else { 0.0 };
        let steps = ((sweep * radius / 3.0).ceil() as usize).max(2);
        let pts: Vec<egui::Pos2> = (0..=steps)
            .map(|i| {
                let a = a0 + gap + (a1 - a0 - 2.0 * gap) * i as f32 / steps as f32;
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        let hot = hover.is_some_and(|(v, _)| {
            let mut a = v.y.atan2(v.x);
            if a < -std::f32::consts::FRAC_PI_2 {
                a += std::f32::consts::TAU;
            }
            (a0..a1).contains(&a)
        });
        if hot {
            tip = Some(s);
        }
        let w = if hot { thick + 4.0 } else { thick };
        ui.painter()
            .add(egui::Shape::line(pts, egui::Stroke::new(w, s.color)));
        start = a1;
    }
    // The centre shows the hovered slice, or the total.
    let (title, sub) = match tip {
        Some(s) => (theme::inr(s.spent, false), s.name.clone()),
        None => (theme::inr(total, false), "spent".to_string()),
    };
    ui.painter().text(
        center - vec2(0.0, 8.0),
        Align2::CENTER_CENTER,
        title,
        FontId::monospace(15.0),
        Color32::WHITE,
    );
    ui.painter().text(
        center + vec2(0.0, 11.0),
        Align2::CENTER_CENTER,
        sub,
        FontId::proportional(12.0),
        theme::MUTED,
    );
    ui.add_space(6.0);
    for s in slices {
        legend_row(ui, s, total);
    }
}

/// Split the slices into two groups of near equal size and cut the rectangle across its long side.
fn tile(slices: &[&Slice], rect: egui::Rect, out: &mut Vec<(egui::Rect, usize)>, all: &[Slice]) {
    if slices.is_empty() {
        return;
    }
    if slices.len() == 1 {
        let i = all
            .iter()
            .position(|a| std::ptr::eq(a, slices[0]))
            .unwrap_or(0);
        out.push((rect, i));
        return;
    }
    let sum: i64 = slices.iter().map(|s| s.spent).sum();
    let mut acc = 0;
    let mut k = 1;
    for (i, s) in slices.iter().enumerate() {
        acc += s.spent;
        k = i + 1;
        if acc * 2 >= sum {
            break;
        }
    }
    k = k.min(slices.len() - 1);
    let first: i64 = slices[..k].iter().map(|s| s.spent).sum();
    let f = first as f32 / sum as f32;
    let (a, b) = if rect.width() >= rect.height() {
        let x = rect.min.x + rect.width() * f;
        (
            egui::Rect::from_min_max(rect.min, egui::pos2(x, rect.max.y)),
            egui::Rect::from_min_max(egui::pos2(x, rect.min.y), rect.max),
        )
    } else {
        let y = rect.min.y + rect.height() * f;
        (
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, y)),
            egui::Rect::from_min_max(egui::pos2(rect.min.x, y), rect.max),
        )
    };
    tile(&slices[..k], a, out, all);
    tile(&slices[k..], b, out, all);
}

fn treemap(ui: &mut egui::Ui, slices: &[Slice], total: i64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
    let refs: Vec<&Slice> = slices.iter().collect();
    let mut tiles = Vec::new();
    tile(&refs, rect, &mut tiles, slices);
    for (r, i) in tiles {
        let s = &slices[i];
        let r = r.shrink(1.5);
        let resp = ui.interact(r, ui.make_persistent_id(("treemap", i)), Sense::hover());
        let fill = if resp.hovered() {
            s.color
        } else {
            s.color.gamma_multiply(0.8)
        };
        ui.painter().rect_filled(r, 4.0, fill);
        if r.width() > 64.0 && r.height() > 34.0 {
            let ink = Color32::from_rgb(0x11, 0x13, 0x15);
            ui.painter().text(
                r.min + vec2(8.0, 7.0),
                Align2::LEFT_TOP,
                &s.name,
                FontId::proportional(12.0),
                ink,
            );
            ui.painter().text(
                r.min + vec2(8.0, 23.0),
                Align2::LEFT_TOP,
                pct(s.spent, total),
                FontId::monospace(11.0),
                ink,
            );
        }
        resp.on_hover_text(format!(
            "{}: {} ({})",
            s.name,
            theme::inr(s.spent, false),
            pct(s.spent, total)
        ));
    }
    ui.add_space(6.0);
    for s in slices {
        legend_row(ui, s, total);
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
