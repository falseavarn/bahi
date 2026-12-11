//! The PDF report. A small layout engine puts text, boxes and pie wedges on A4 pages, then a
//! second pass numbers the pages. Fonts are embedded so the rupee sign prints.
//!
//! Layout works from the top of the page down (`y` grows downward). The writer flips it.

use super::{AccountReport, Block, Fonts, Report, fmt, slices};
use pdf_oxide::{
    elements::{ContentElement, PathContent, PathOperation},
    geometry::Rect,
    layout::Color,
    writer::{EmbeddedFont, PdfWriter, PdfWriterConfig},
};

const W: f32 = 595.28;
const H: f32 = 841.89;
const M: f32 = 40.0;
const BOTTOM: f32 = H - 46.0;

type Rgb = (u8, u8, u8);
const INK: Rgb = (0x11, 0x13, 0x15);
const GROUND: Rgb = (0xFA, 0xFA, 0xF9);
const STEP: Rgb = (0xF0, 0xF0, 0xEC);
const ZEBRA: Rgb = (0xF6, 0xF6, 0xF3);
const MUTED: Rgb = (0x57, 0x5B, 0x62);
const LIGHT: Rgb = (0xC9, 0xCB, 0xD0);
const EMBER: Rgb = (0xF4, 0x62, 0x3A);
const CREDIT: Rgb = (0x1E, 0x7A, 0x4C);

enum Cmd {
    Text {
        x: f32,
        y: f32,
        size: f32,
        bold: bool,
        rgb: Rgb,
        s: String,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: Rgb,
    },
    Path {
        ops: Vec<PathOperation>,
        fill: Option<Rgb>,
        stroke: Option<(Rgb, f32)>,
        round: bool,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Right,
}

struct Col {
    head: &'static str,
    x: f32,
    w: f32,
    align: Align,
}

struct Doc {
    pages: Vec<Vec<Cmd>>,
    y: f32,
    reg: EmbeddedFont,
    bold: EmbeddedFont,
}

impl Doc {
    fn new(f: &Fonts) -> Result<Doc, String> {
        Ok(Doc {
            pages: vec![vec![]],
            y: M,
            reg: EmbeddedFont::from_data(None, f.regular.to_vec())?,
            bold: EmbeddedFont::from_data(None, f.bold.to_vec())?,
        })
    }

    fn cmds(&mut self) -> &mut Vec<Cmd> {
        self.pages.last_mut().unwrap()
    }

    fn new_page(&mut self) {
        self.pages.push(vec![]);
        self.y = M;
    }

    /// Start a new page unless `h` points fit on this one.
    fn need(&mut self, h: f32) -> bool {
        if self.y + h > BOTTOM {
            self.new_page();
            true
        } else {
            false
        }
    }

    fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        if bold { &self.bold } else { &self.reg }.text_width(&clean(s), size)
    }

    /// Cut the text to fit `max` points, with ".." at the end.
    fn fit(&self, s: &str, size: f32, bold: bool, max: f32) -> String {
        let s = clean(s);
        if self.width(&s, size, bold) <= max {
            return s;
        }
        let mut t: String = s.chars().collect();
        while !t.is_empty() && self.width(&format!("{t}.."), size, bold) > max {
            t.pop();
        }
        format!("{}..", t.trim_end())
    }

    fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, rgb: Rgb, s: &str) {
        let s = clean(s);
        self.cmds().push(Cmd::Text {
            x,
            y,
            size,
            bold,
            rgb,
            s,
        });
    }

    fn text_right(&mut self, right: f32, y: f32, size: f32, bold: bool, rgb: Rgb, s: &str) {
        let x = right - self.width(s, size, bold);
        self.text(x, y, size, bold, rgb, s);
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: Rgb) {
        self.cmds().push(Cmd::Rect { x, y, w, h, rgb });
    }

    /// Wrap text to `max` points. Returns the number of lines drawn.
    fn paragraph(&mut self, x: f32, max: f32, size: f32, rgb: Rgb, s: &str) -> usize {
        let mut line = String::new();
        let mut lines = vec![];
        for word in s.split_whitespace() {
            let try_line = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if self.width(&try_line, size, false) > max && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = try_line;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        for l in &lines {
            self.need(size * 1.5);
            self.y += size * 1.45;
            let y = self.y;
            self.text(x, y, size, false, rgb, l);
        }
        lines.len()
    }

    fn heading(&mut self, s: &str) {
        self.need(60.0);
        self.y += 26.0;
        let y = self.y;
        self.text(M, y, 15.0, true, INK, s);
        self.y += 8.0;
    }

    fn gap(&mut self, h: f32) {
        self.y += h;
    }

    /// Boxes with a small label above a large value.
    fn figures(&mut self, items: &[(&str, String)]) {
        self.need(58.0);
        let gap = 8.0;
        let w = (W - 2.0 * M - gap * (items.len() as f32 - 1.0)) / items.len() as f32;
        let top = self.y + 4.0;
        for (i, (k, v)) in items.iter().enumerate() {
            let x = M + i as f32 * (w + gap);
            self.rect(x, top, w, 48.0, STEP);
            self.text(x + 10.0, top + 15.0, 8.5, false, MUTED, k);
            let size = if self.width(v, 15.0, true) > w - 20.0 {
                11.5
            } else {
                15.0
            };
            self.text(x + 10.0, top + 37.0, size, true, INK, v);
        }
        self.y = top + 48.0 + 6.0;
    }

    fn pie(&mut self, cx: f32, cy: f32, r: f32, block: &Block) {
        let sl = slices(&block.categories);
        let total: f64 = sl.iter().map(|s| s.share).sum();
        if sl.is_empty() || total <= 0.0 {
            return;
        }
        let mut a0 = -std::f64::consts::FRAC_PI_2;
        for s in &sl {
            let sweep = s.share / total * std::f64::consts::TAU;
            let mut ops = vec![];
            if sl.len() > 1 {
                ops.push(PathOperation::MoveTo(cx, cy));
            }
            let steps = (sweep / (std::f64::consts::FRAC_PI_2)).ceil().max(1.0) as usize;
            let da = sweep / steps as f64;
            let k = 4.0 / 3.0 * (da / 4.0).tan();
            for i in 0..steps {
                let (s0, e0) = (a0 + da * i as f64, a0 + da * (i + 1) as f64);
                let p = |a: f64| {
                    (
                        cx as f64 + r as f64 * a.cos(),
                        cy as f64 + r as f64 * a.sin(),
                    )
                };
                let (x0, y0) = p(s0);
                let (x1, y1) = p(e0);
                if i == 0 {
                    if sl.len() > 1 {
                        ops.push(PathOperation::LineTo(x0 as f32, y0 as f32));
                    } else {
                        ops.push(PathOperation::MoveTo(x0 as f32, y0 as f32));
                    }
                }
                let r = r as f64;
                ops.push(PathOperation::CurveTo(
                    (x0 - k * r * s0.sin()) as f32,
                    (y0 + k * r * s0.cos()) as f32,
                    (x1 + k * r * e0.sin()) as f32,
                    (y1 - k * r * e0.cos()) as f32,
                    x1 as f32,
                    y1 as f32,
                ));
            }
            ops.push(PathOperation::ClosePath);
            self.cmds().push(Cmd::Path {
                ops,
                fill: Some(s.rgb),
                stroke: Some((GROUND, 1.5)),
                round: false,
            });
            a0 += sweep;
        }
    }

    /// Pie on the left, legend with values on the right.
    fn spend(&mut self, block: &Block) {
        let sl = slices(&block.categories);
        if sl.is_empty() {
            self.need(24.0);
            self.y += 16.0;
            let y = self.y;
            self.text(M, y, 9.0, false, MUTED, "No spending in this period.");
            self.y += 8.0;
            return;
        }
        let h = (sl.len() as f32 * 20.0).max(150.0);
        self.need(h + 10.0);
        let (cx, cy, r) = (M + 72.0, self.y + 12.0 + 72.0, 70.0);
        self.pie(cx, cy, r, block);
        let lx = M + 170.0;
        let right = W - M;
        let mut y = self.y + 12.0;
        for s in &sl {
            self.rect(lx, y + 1.0, 9.0, 9.0, s.rgb);
            let name = self.fit(&s.name, 9.0, false, right - lx - 150.0);
            self.text(lx + 16.0, y + 9.0, 9.0, false, INK, &name);
            self.text_right(right - 52.0, y + 9.0, 9.0, true, INK, &fmt::inr(s.spent));
            self.text_right(right, y + 9.0, 9.0, false, MUTED, &fmt::percent(s.share));
            y += 20.0;
        }
        self.y += h + 14.0;
    }

    /// A table that repeats its header on each page.
    fn table(&mut self, cols: &[Col], rows: &[Vec<String>], size: f32) {
        let rh = size + 8.0;
        let head = |d: &mut Doc| {
            let top = d.y;
            d.rect(M, top, W - 2.0 * M, rh, STEP);
            for c in cols {
                match c.align {
                    Align::Left => d.text(c.x + 4.0, top + rh - 6.0, size, true, MUTED, c.head),
                    Align::Right => {
                        d.text_right(c.x + c.w - 4.0, top + rh - 6.0, size, true, MUTED, c.head)
                    }
                }
            }
            d.y += rh;
        };
        self.need(rh * 3.0);
        self.y += 4.0;
        head(self);
        for (i, row) in rows.iter().enumerate() {
            if self.need(rh) {
                head(self);
            }
            let top = self.y;
            if i % 2 == 1 {
                self.rect(M, top, W - 2.0 * M, rh, ZEBRA);
            }
            for (c, cell) in cols.iter().zip(row) {
                let credit = cell.starts_with('+');
                let shown = self.fit(cell.trim_start_matches('+'), size, false, c.w - 8.0);
                let rgb = if credit { CREDIT } else { INK };
                match c.align {
                    Align::Left => self.text(c.x + 4.0, top + rh - 6.0, size, false, rgb, &shown),
                    Align::Right => {
                        self.text_right(c.x + c.w - 4.0, top + rh - 6.0, size, false, rgb, &shown)
                    }
                }
            }
            self.y += rh;
        }
        self.y += 4.0;
    }

    fn mark(&mut self, x: f32, y: f32, s: f32) {
        let p = |a: f32, b: f32| (x + a * s / 64.0, y + b * s / 64.0);
        let q = |ops: Vec<PathOperation>, rgb: Rgb, d: &mut Doc| {
            d.cmds().push(Cmd::Path {
                ops,
                fill: None,
                stroke: Some((rgb, 4.5 * s / 64.0)),
                round: true,
            });
        };
        let (x0, y0) = p(14.0, 30.0);
        let (x1, y1) = p(14.0, 22.0);
        let mut book = vec![
            PathOperation::MoveTo(x0, y0),
            PathOperation::LineTo(p(14.0, 49.0).0, p(14.0, 49.0).1),
        ];
        for (a, b, c, d, e, f) in [
            (14.0, 53.5, 17.5, 56.0, 21.0, 56.0),
            (43.0, 56.0, 50.0, 56.0, 50.0, 49.0),
            (50.0, 15.0, 50.0, 8.0, 43.0, 8.0),
            (21.0, 8.0, 14.0, 8.0, 14.0, 15.0),
        ] {
            if (a, b) == (14.0, 53.5) || (a, b) == (50.0, 15.0) || (a, b) == (21.0, 8.0) {
                let (c1, c2, c3) = (p(a, b), p(c, d), p(e, f));
                book.push(PathOperation::CurveTo(c1.0, c1.1, c2.0, c2.1, c3.0, c3.1));
            } else {
                let (e1, f1) = p(e, f);
                book.push(PathOperation::LineTo(e1, f1));
            }
        }
        book.push(PathOperation::LineTo(x1, y1));
        q(book, GROUND, self);
        let (a, b) = (p(23.0, 17.0), p(23.0, 47.0));
        q(
            vec![
                PathOperation::MoveTo(a.0, a.1),
                PathOperation::LineTo(b.0, b.1),
            ],
            GROUND,
            self,
        );
        let (a, b) = (p(9.0, 32.0), p(55.0, 32.0));
        q(
            vec![
                PathOperation::MoveTo(a.0, a.1),
                PathOperation::LineTo(b.0, b.1),
            ],
            EMBER,
            self,
        );
    }
}

/// Text the fonts can show: control characters go, and the minus sign becomes a hyphen.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .filter(|c| !c.is_control())
        .collect()
}

fn rupee(p: i64) -> String {
    fmt::inr(p)
}

fn overview(d: &mut Doc, r: &Report) {
    // Header band.
    d.rect(0.0, 0.0, W, 168.0, INK);
    d.mark(M, 30.0, 26.0);
    d.text(M + 36.0, 49.0, 15.0, true, GROUND, "Bahi");
    d.text(M, 104.0, 30.0, true, GROUND, "Spending report");
    let scope = d.fit(&r.scope, 10.0, false, W - 2.0 * M);
    d.text(M, 126.0, 10.0, false, LIGHT, &scope);
    d.text(
        M,
        141.0,
        10.0,
        false,
        LIGHT,
        &format!("{}. Made on {}.", r.period(), fmt::date(r.generated)),
    );
    let f = &r.all.figures;
    let label = if f.net >= 0 {
        "Left over"
    } else {
        "Overspent by"
    };
    d.text_right(W - M, 52.0, 9.0, false, LIGHT, label);
    d.text_right(W - M, 84.0, 26.0, true, GROUND, &rupee(f.net.abs()));
    d.y = 176.0;
    d.figures(&[
        ("Income", rupee(f.income)),
        ("Spent", rupee(f.spent)),
        ("Saved of income", fmt::rate(f.savings_rate)),
        ("Balance now", rupee(r.balance)),
    ]);
    d.heading("Where the money went");
    d.spend(&r.all);
    d.heading("Month by month");
    months(d, &r.all);
    d.heading("Habits");
    habits(d, &r.all);
    d.heading("Biggest expenses");
    biggest(d, &r.all);
    d.heading("Top merchants");
    merchants(d, &r.all);
    tag_table(d, &r.all);
    d.heading("What may come next");
    outlook(d, r);
    d.heading("Charges that repeat");
    recurring(d, r);
    d.heading("Accounts");
    let cols = [
        Col {
            head: "Account",
            x: M,
            w: 170.0,
            align: Align::Left,
        },
        Col {
            head: "Opening",
            x: M + 170.0,
            w: 80.0,
            align: Align::Right,
        },
        Col {
            head: "Closing",
            x: M + 250.0,
            w: 80.0,
            align: Align::Right,
        },
        Col {
            head: "Income",
            x: M + 330.0,
            w: 80.0,
            align: Align::Right,
        },
        Col {
            head: "Spent",
            x: M + 410.0,
            w: 80.0,
            align: Align::Right,
        },
        Col {
            head: "Rows",
            x: M + 490.0,
            w: 25.0,
            align: Align::Right,
        },
    ];
    let rows: Vec<Vec<String>> = r
        .accounts
        .iter()
        .map(|a| {
            vec![
                a.name.clone(),
                rupee(a.opening),
                rupee(a.closing),
                rupee(a.block.figures.income),
                rupee(a.block.figures.spent),
                a.block.figures.rows.to_string(),
            ]
        })
        .collect();
    d.table(&cols, &rows, 8.0);
    d.heading("How to read this report");
    for line in [
        "Amounts are in Indian rupees. Money in is a credit and money out is a debit.",
        "A credit with no category, or in Income, counts as income. Every other row counts as spending. A refund in a spending category lowers spending.",
        if r.counts_transfers {
            "Moves between your own accounts are counted."
        } else {
            "Moves between your own accounts are found by matching equal and opposite amounts within two days. They are left out of income and spending."
        },
        "Each statement row was checked against the bank's balance when it was imported.",
        "Projections are estimates from recent months. They do not know about bills or income that have not happened yet.",
        "Customer IDs and account numbers show only their last four characters.",
    ] {
        d.paragraph(M, W - 2.0 * M, 8.5, MUTED, line);
        d.gap(3.0);
    }
}

fn months(d: &mut Doc, b: &Block) {
    let cols = [
        Col {
            head: "Month",
            x: M,
            w: 120.0,
            align: Align::Left,
        },
        Col {
            head: "Income",
            x: M + 120.0,
            w: 120.0,
            align: Align::Right,
        },
        Col {
            head: "Spent",
            x: M + 240.0,
            w: 120.0,
            align: Align::Right,
        },
        Col {
            head: "Net",
            x: M + 360.0,
            w: 110.0,
            align: Align::Right,
        },
        Col {
            head: "Rows",
            x: M + 470.0,
            w: 45.0,
            align: Align::Right,
        },
    ];
    let rows: Vec<Vec<String>> = b
        .months
        .iter()
        .map(|m| {
            vec![
                fmt::month(m.start),
                rupee(m.income),
                rupee(m.spent),
                rupee(m.net()),
                m.count.to_string(),
            ]
        })
        .collect();
    d.table(&cols, &rows, 8.5);
}

fn habits(d: &mut Doc, b: &Block) {
    let f = &b.figures;
    let busiest = b
        .weekdays
        .iter()
        .enumerate()
        .max_by_key(|(_, w)| w.0)
        .filter(|(_, w)| w.0 > 0)
        .map(|(i, _)| fmt::WEEKDAYS[i]);
    let mut lines = vec![
        format!(
            "Average per day: {}. Average per month: {}.",
            rupee(f.avg_daily_spend),
            rupee(f.avg_monthly_spend)
        ),
        format!(
            "{} rows: {} debits and {} credits.",
            f.rows, f.debits, f.credits
        ),
    ];
    if let Some(w) = busiest {
        lines.push(format!("Busiest weekday for spending: {w}."));
    }
    if let Some(s) = f.unnamed_share {
        lines.push(format!(
            "Spending with no category: {} ({}).",
            rupee(f.unnamed_spend),
            fmt::percent(s)
        ));
    }
    if f.left_out > 0 {
        lines.push(format!(
            "{} rows were left out as moves between your own accounts.",
            f.left_out
        ));
    }
    for l in lines {
        d.paragraph(M, W - 2.0 * M, 9.0, INK, &l);
    }
    d.gap(6.0);
    let cols = [
        Col {
            head: "Weekday",
            x: M,
            w: 170.0,
            align: Align::Left,
        },
        Col {
            head: "Spent",
            x: M + 170.0,
            w: 120.0,
            align: Align::Right,
        },
        Col {
            head: "Rows",
            x: M + 290.0,
            w: 60.0,
            align: Align::Right,
        },
    ];
    let rows: Vec<Vec<String>> = b
        .weekdays
        .iter()
        .enumerate()
        .map(|(i, (a, n))| vec![fmt::WEEKDAYS[i].to_string(), rupee(*a), n.to_string()])
        .collect();
    d.table(&cols, &rows, 8.5);
}

fn tag_table(d: &mut Doc, b: &Block) {
    if b.tags.is_empty() {
        return;
    }
    d.heading("Spending by tag");
    d.paragraph(
        M,
        W - 2.0 * M,
        8.5,
        MUTED,
        "A row with two tags counts under both, so these rows add up to more than the total.",
    );
    let cols = [
        Col {
            head: "Tag",
            x: M,
            w: 280.0,
            align: Align::Left,
        },
        Col {
            head: "Rows",
            x: M + 280.0,
            w: 60.0,
            align: Align::Right,
        },
        Col {
            head: "Spent",
            x: M + 340.0,
            w: 120.0,
            align: Align::Right,
        },
    ];
    let rows: Vec<Vec<String>> = b
        .tags
        .iter()
        .map(|t| vec![t.name.clone(), t.count.to_string(), rupee(t.spent)])
        .collect();
    d.table(&cols, &rows, 8.5);
}

fn biggest(d: &mut Doc, b: &Block) {
    let cols = [
        Col {
            head: "Date",
            x: M,
            w: 70.0,
            align: Align::Left,
        },
        Col {
            head: "Narration",
            x: M + 70.0,
            w: 275.0,
            align: Align::Left,
        },
        Col {
            head: "Category",
            x: M + 345.0,
            w: 90.0,
            align: Align::Left,
        },
        Col {
            head: "Amount",
            x: M + 435.0,
            w: 80.0,
            align: Align::Right,
        },
    ];
    let rows: Vec<Vec<String>> = b.largest.iter().map(expense_row).collect();
    d.table(&cols, &rows, 8.0);
}

fn expense_row(l: &super::Line) -> Vec<String> {
    vec![
        fmt::date(l.date),
        l.narration.clone(),
        l.category.clone().unwrap_or_else(|| "Uncategorized".into()),
        rupee(l.amount),
    ]
}

fn merchants(d: &mut Doc, b: &Block) {
    if b.merchants.is_empty() {
        d.paragraph(
            M,
            W - 2.0 * M,
            9.0,
            MUTED,
            "No rule matched a merchant yet. Add patterns in Bahi to name more of them.",
        );
        return;
    }
    let cols = [
        Col {
            head: "Merchant",
            x: M,
            w: 280.0,
            align: Align::Left,
        },
        Col {
            head: "Rows",
            x: M + 280.0,
            w: 60.0,
            align: Align::Right,
        },
        Col {
            head: "Spent",
            x: M + 340.0,
            w: 120.0,
            align: Align::Right,
        },
    ];
    let rows: Vec<Vec<String>> = b
        .merchants
        .iter()
        .map(|m| vec![m.name.clone(), m.count.to_string(), rupee(m.spent)])
        .collect();
    d.table(&cols, &rows, 8.5);
}

fn outlook(d: &mut Doc, r: &Report) {
    let mut lines = vec![];
    if let Some(p) = &r.month_pace {
        lines.push(format!(
            "This month so far: {}. At the same daily pace the month ends near {}.",
            rupee(p.spent_so_far),
            rupee(p.projected)
        ));
    }
    if let Some(y) = &r.year {
        lines.push(format!(
            "Financial year from {}: {} spent so far. Projected to 31 March: {}, using this month's pace and the average of the last three full months.",
            fmt::date(y.fy_start),
            rupee(y.spent_so_far),
            rupee(y.projected)
        ));
    }
    if let Some(b) = &r.runway {
        let dir = if b.monthly_net < 0 { "falls" } else { "grows" };
        let mut s = format!(
            "The balance is {}. At the recent average it {dir} by {} a month.",
            rupee(r.balance),
            rupee(b.monthly_net.abs())
        );
        match b.runway {
            Some(0) => s.push_str(" It runs out in less than a month."),
            Some(m) => s.push_str(&format!(" It runs out in about {m} months.")),
            None => {}
        }
        lines.push(s);
        if let Some((m, v)) = b.balances.last() {
            lines.push(format!(
                "Six months ahead ({}): {}.",
                fmt::month(*m),
                rupee(*v)
            ));
        }
    }
    if lines.is_empty() {
        lines
            .push("Projections need at least one full month before the latest transaction.".into());
    }
    for l in lines {
        d.paragraph(M, W - 2.0 * M, 9.0, INK, &l);
        d.gap(3.0);
    }
}

fn recurring(d: &mut Doc, r: &Report) {
    if r.recurring.is_empty() {
        d.paragraph(
            M,
            W - 2.0 * M,
            9.0,
            MUTED,
            "No merchant charged a similar amount in each of the last three full months.",
        );
        return;
    }
    let cols = [
        Col {
            head: "Merchant",
            x: M,
            w: 200.0,
            align: Align::Left,
        },
        Col {
            head: "Usual amount",
            x: M + 200.0,
            w: 100.0,
            align: Align::Right,
        },
        Col {
            head: "Last charged",
            x: M + 300.0,
            w: 100.0,
            align: Align::Left,
        },
        Col {
            head: "Next expected",
            x: M + 400.0,
            w: 115.0,
            align: Align::Left,
        },
    ];
    let rows: Vec<Vec<String>> = r
        .recurring
        .iter()
        .map(|c| {
            vec![
                c.merchant.clone(),
                rupee(c.amount),
                fmt::date(c.last_date),
                fmt::date(c.next_expected),
            ]
        })
        .collect();
    d.table(&cols, &rows, 8.5);
}

fn account(d: &mut Doc, a: &AccountReport) {
    d.new_page();
    d.rect(0.0, 0.0, W, 96.0, INK);
    let name = d.fit(&a.name, 20.0, true, W - 2.0 * M);
    d.text(M, 50.0, 20.0, true, GROUND, &name);
    let period = match (a.from, a.to) {
        (Some(x), Some(y)) => format!("{} to {}", fmt::date(x), fmt::date(y)),
        _ => "No transactions in this period".into(),
    };
    let sub = format!(
        "{}, customer {}, account {}. {period}.",
        a.bank,
        fmt::mask(&a.customer_id),
        fmt::mask(&a.account_no)
    );
    let sub = d.fit(&sub, 9.0, false, W - 2.0 * M);
    d.text(M, 72.0, 9.0, false, LIGHT, &sub);
    d.y = 104.0;
    let f = &a.block.figures;
    d.figures(&[
        ("Opening balance", rupee(a.opening)),
        ("Closing balance", rupee(a.closing)),
        ("Income", rupee(f.income)),
        ("Spent", rupee(f.spent)),
    ]);
    d.heading("Where the money went");
    d.spend(&a.block);
    d.heading("Month by month");
    months(d, &a.block);
    d.heading("Top merchants");
    merchants(d, &a.block);
    tag_table(d, &a.block);
    d.heading(&format!("Expenses ({})", a.block.expenses.len()));
    if a.block.expenses.is_empty() {
        d.paragraph(M, W - 2.0 * M, 9.0, MUTED, "No spending in this period.");
        return;
    }
    let cols = [
        Col {
            head: "Date",
            x: M,
            w: 62.0,
            align: Align::Left,
        },
        Col {
            head: "Narration",
            x: M + 62.0,
            w: 265.0,
            align: Align::Left,
        },
        Col {
            head: "Category",
            x: M + 327.0,
            w: 90.0,
            align: Align::Left,
        },
        Col {
            head: "Amount",
            x: M + 417.0,
            w: 98.0,
            align: Align::Right,
        },
    ];
    let rows: Vec<Vec<String>> = a.block.expenses.iter().map(expense_row).collect();
    d.table(&cols, &rows, 7.5);
}

fn c(rgb: Rgb) -> Color {
    Color::new(
        rgb.0 as f32 / 255.0,
        rgb.1 as f32 / 255.0,
        rgb.2 as f32 / 255.0,
    )
}

pub fn render(r: &Report, f: &Fonts) -> Result<Vec<u8>, String> {
    let mut d = Doc::new(f)?;
    overview(&mut d, r);
    for a in &r.accounts {
        account(&mut d, a);
    }
    // Footers need the page count.
    let n = d.pages.len();
    for i in 0..n {
        let scope = d.fit(&r.scope, 8.0, false, 300.0);
        let right = format!("Page {} of {n}", i + 1);
        let (l, rr) = (format!("Bahi. {scope}"), right);
        d.pages[i].push(Cmd::Text {
            x: M,
            y: H - 24.0,
            size: 8.0,
            bold: false,
            rgb: MUTED,
            s: clean(&l),
        });
        let x = W - M - d.width(&rr, 8.0, false);
        d.pages[i].push(Cmd::Text {
            x,
            y: H - 24.0,
            size: 8.0,
            bold: false,
            rgb: MUTED,
            s: rr,
        });
    }

    let mut w = PdfWriter::with_config(
        PdfWriterConfig::default()
            .with_title(format!("Spending report, {}", r.period()))
            .with_author("Bahi")
            .with_subject(r.scope.clone()),
    );
    let reg = w.register_embedded_font(EmbeddedFont::from_data(None, f.regular.to_vec())?);
    let bold = w.register_embedded_font(EmbeddedFont::from_data(None, f.bold.to_vec())?);
    for cmds in &d.pages {
        let mut p = w.add_page(W, H);
        for cmd in cmds {
            match cmd {
                Cmd::Rect { x, y, w, h, rgb } => {
                    p.fill_rect_colored(
                        *x,
                        H - y - h,
                        *w,
                        *h,
                        rgb.0 as f32 / 255.0,
                        rgb.1 as f32 / 255.0,
                        rgb.2 as f32 / 255.0,
                    );
                }
                Cmd::Text {
                    x,
                    y,
                    size,
                    bold: b,
                    rgb,
                    s,
                } => {
                    p.set_fill_color(
                        rgb.0 as f32 / 255.0,
                        rgb.1 as f32 / 255.0,
                        rgb.2 as f32 / 255.0,
                    );
                    p.add_embedded_text(s, *x, H - y, if *b { &bold } else { &reg }, *size);
                }
                Cmd::Path {
                    ops,
                    fill,
                    stroke,
                    round,
                } => {
                    let flipped: Vec<PathOperation> = ops
                        .iter()
                        .map(|o| match *o {
                            PathOperation::MoveTo(x, y) => PathOperation::MoveTo(x, H - y),
                            PathOperation::LineTo(x, y) => PathOperation::LineTo(x, H - y),
                            PathOperation::CurveTo(a, b, c2, d2, e, f2) => {
                                PathOperation::CurveTo(a, H - b, c2, H - d2, e, H - f2)
                            }
                            other => other,
                        })
                        .collect();
                    let mut path = PathContent::new(Rect::new(0.0, 0.0, W, H));
                    path.operations = flipped;
                    path.fill_color = fill.map(c);
                    path.stroke_color = stroke.map(|(rgb, _)| c(rgb));
                    if let Some((_, width)) = stroke {
                        path.stroke_width = *width;
                    }
                    if *round {
                        path.line_cap = pdf_oxide::elements::LineCap::Round;
                        path.line_join = pdf_oxide::elements::LineJoin::Round;
                    }
                    p.add_element(&ContentElement::Path(path));
                }
            }
        }
    }
    w.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_a_readable_pdf() {
        let fonts = Fonts {
            regular: include_bytes!("../../../bahi-ui/assets/fonts/Inter-Regular.ttf"),
            bold: include_bytes!("../../../bahi-ui/assets/fonts/SpaceGrotesk-Bold.ttf"),
        };
        let bytes = render(&super::super::testdata::report(), &fonts).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        let path = std::env::temp_dir().join(format!("bahi_pdf_test_{}.pdf", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let text = crate::pdf::to_text(path.to_str().unwrap(), None).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(text.contains("Spending report"));
        assert!(text.contains("XXXX2223"));
        assert!(text.contains('\u{20B9}'));
        assert!(text.contains("Page 1 of "));
    }

    #[test]
    fn clean_keeps_text_the_fonts_can_show() {
        assert_eq!(clean("\u{2212}\u{20B9}5\u{0}\n"), "-\u{20B9}5");
    }
}
