//! One self-contained web page: tabs for the overview and for each account, charts drawn as
//! inline SVG, fonts embedded. It needs no network and no other file. Without script every
//! panel shows one after another, and printing does the same.

use super::{AccountReport, Block, Fonts, Report, fmt, slices};
use std::fmt::Write;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn hex((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// A filled pie. One slice that is the whole is drawn as a circle.
fn pie(block: &Block) -> String {
    let sl = slices(&block.categories);
    if sl.is_empty() {
        return String::new();
    }
    let (cx, cy, r) = (110.0_f64, 110.0_f64, 104.0_f64);
    let mut svg = String::from(
        "<svg class=\"pie\" viewBox=\"0 0 220 220\" role=\"img\" aria-label=\"Spending by category\">",
    );
    if sl.len() == 1 {
        let _ = write!(
            svg,
            "<circle cx=\"110\" cy=\"110\" r=\"{r}\" fill=\"{}\"/>",
            hex(sl[0].rgb)
        );
    } else {
        let mut a0 = -std::f64::consts::FRAC_PI_2;
        let total: f64 = sl.iter().map(|s| s.share).sum();
        for s in &sl {
            let a1 = a0 + s.share / total * std::f64::consts::TAU;
            let (x0, y0) = (cx + r * a0.cos(), cy + r * a0.sin());
            let (x1, y1) = (cx + r * a1.cos(), cy + r * a1.sin());
            let large = u8::from(a1 - a0 > std::f64::consts::PI);
            let _ = write!(
                svg,
                "<path d=\"M{cx} {cy} L{x0:.2} {y0:.2} A{r} {r} 0 {large} 1 {x1:.2} {y1:.2} Z\" fill=\"{}\" stroke=\"var(--ground)\" stroke-width=\"2\"><title>{}: {}</title></path>",
                hex(s.rgb),
                esc(&s.name),
                fmt::inr(s.spent)
            );
            a0 = a1;
        }
    }
    svg.push_str("</svg>");
    svg
}

fn legend(block: &Block) -> String {
    let mut s = String::from("<ul class=\"legend\">");
    for sl in slices(&block.categories) {
        let _ = write!(
            s,
            "<li><i style=\"background:{}\"></i><span>{}</span><b>{}</b><em>{}</em></li>",
            hex(sl.rgb),
            esc(&sl.name),
            fmt::inr(sl.spent),
            fmt::percent(sl.share)
        );
    }
    s.push_str("</ul>");
    s
}

fn all_categories(block: &Block) -> String {
    let mut s = String::from(
        "<details><summary>All categories</summary><div class=\"scroll\"><table><thead><tr><th>Category</th><th class=\"n\">Rows</th><th class=\"n\">Spent</th><th class=\"n\">Share</th></tr></thead><tbody>",
    );
    for c in &block.categories {
        let _ = write!(
            s,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            esc(&c.name),
            c.count,
            fmt::inr(c.spent),
            fmt::percent(c.share)
        );
    }
    s.push_str("</tbody></table></div></details>");
    s
}

fn spend_section(block: &Block) -> String {
    if block.categories.iter().all(|c| c.spent <= 0) {
        return "<p class=\"quiet\">No spending in this period.</p>".into();
    }
    format!(
        "<div class=\"split\">{}{}</div>{}",
        pie(block),
        legend(block),
        all_categories(block)
    )
}

/// Paired bars per month: income and spending on one scale.
fn months_chart(block: &Block) -> String {
    let m = &block.months;
    if m.is_empty() {
        return String::new();
    }
    let top = m
        .iter()
        .map(|b| b.income.max(b.spent))
        .max()
        .unwrap_or(1)
        .max(1) as f64;
    let (w, h, pad) = (48.0, 180.0, 22.0);
    let width = w * m.len() as f64 + 8.0;
    let mut s = format!(
        "<div class=\"scroll\"><svg class=\"bars\" viewBox=\"0 0 {width} {}\" style=\"width:100%;max-width:{}px;min-width:{width}px\" role=\"img\" aria-label=\"Income and spending by month\">",
        h + pad,
        width * 1.35
    );
    for (i, b) in m.iter().enumerate() {
        let x = 4.0 + w * i as f64;
        let (hi, hs) = (b.income as f64 / top * h, b.spent.max(0) as f64 / top * h);
        let _ = write!(
            s,
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"18\" height=\"{:.1}\" fill=\"var(--credit)\"><title>{} income {}</title></rect>\
             <rect x=\"{:.1}\" y=\"{:.1}\" width=\"18\" height=\"{:.1}\" fill=\"var(--ember)\"><title>{} spent {}</title></rect>\
             <text x=\"{:.1}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
            x + 4.0,
            h - hi,
            hi,
            fmt::month(b.start),
            fmt::inr(b.income),
            x + 24.0,
            h - hs,
            hs,
            fmt::month(b.start),
            fmt::inr(b.spent),
            x + 24.0,
            h + 16.0,
            &fmt::month(b.start)[..3]
        );
    }
    s.push_str("</svg></div><p class=\"key\"><i style=\"background:var(--credit)\"></i>Income <i style=\"background:var(--ember)\"></i>Spent</p>");
    s
}

fn months_table(block: &Block) -> String {
    let mut s = String::from(
        "<div class=\"scroll\"><table><thead><tr><th>Month</th><th class=\"n\">Income</th><th class=\"n\">Spent</th><th class=\"n\">Net</th><th class=\"n\">Rows</th></tr></thead><tbody>",
    );
    for b in &block.months {
        let _ = write!(
            s,
            "<tr><td>{}</td><td class=\"n cr\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            fmt::month(b.start),
            fmt::inr(b.income),
            fmt::inr(b.spent),
            fmt::inr(b.net()),
            b.count
        );
    }
    s.push_str("</tbody></table></div>");
    s
}

fn weekdays(block: &Block) -> String {
    let top = block.weekdays.iter().map(|w| w.0).max().unwrap_or(0).max(1) as f64;
    let mut s = String::from("<ul class=\"hbars\">");
    for (i, (amt, n)) in block.weekdays.iter().enumerate() {
        let _ = write!(
            s,
            "<li><span>{}</span><div><u style=\"width:{:.1}%\"></u></div><b>{}</b><em>{} rows</em></li>",
            fmt::WEEKDAYS[i],
            (*amt).max(0) as f64 / top * 100.0,
            fmt::inr(*amt),
            n
        );
    }
    s.push_str("</ul>");
    s
}

fn merchants(block: &Block) -> String {
    if block.merchants.is_empty() {
        return "<p class=\"quiet\">No rule matched a merchant yet. Add patterns in Bahi to name more of them.</p>".into();
    }
    let mut s = String::from(
        "<div class=\"scroll\"><table><thead><tr><th>Merchant</th><th class=\"n\">Rows</th><th class=\"n\">Spent</th></tr></thead><tbody>",
    );
    for m in &block.merchants {
        let _ = write!(
            s,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            esc(&m.name),
            m.count,
            fmt::inr(m.spent)
        );
    }
    s.push_str("</tbody></table></div>");
    s
}

type Colors = std::collections::HashMap<String, (u8, u8, u8)>;

/// A tag as a small colored chip. A tag with no color shows as plain text.
fn chip(tag: &str, colors: &Colors) -> String {
    match colors.get(tag) {
        Some(c) => format!(
            "<span class=\"tg\"><i style=\"background:{}\"></i>{}</span>",
            hex(*c),
            esc(tag)
        ),
        None => format!("<span class=\"tg\">{}</span>", esc(tag)),
    }
}

fn tags(block: &Block, colors: &Colors) -> String {
    if block.tags.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "<h3>Spending by tag</h3><p class=\"quiet\">A row with two tags counts under both, so these rows add up to more than the total.</p><div class=\"scroll\"><table><thead><tr><th>Tag</th><th class=\"n\">Rows</th><th class=\"n\">Spent</th></tr></thead><tbody>",
    );
    for t in &block.tags {
        let _ = write!(
            s,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            chip(&t.name, colors),
            t.count,
            fmt::inr(t.spent)
        );
    }
    s.push_str("</tbody></table></div>");
    s
}

fn largest(block: &Block) -> String {
    let mut s = String::from("<ol class=\"big\">");
    for l in &block.largest {
        let _ = write!(
            s,
            "<li><b>{}</b><span>{}</span><em>{} on {}</em></li>",
            fmt::inr(l.amount),
            esc(&l.narration),
            esc(l.category.as_deref().unwrap_or("No category")),
            fmt::date(l.date)
        );
    }
    s.push_str("</ol>");
    s
}

fn facts(b: &Block) -> String {
    let f = &b.figures;
    let busiest = b
        .weekdays
        .iter()
        .enumerate()
        .max_by_key(|(_, w)| w.0)
        .filter(|(_, w)| w.0 > 0)
        .map(|(i, _)| fmt::WEEKDAYS[i]);
    let mut items = vec![
        ("Average per day", fmt::inr(f.avg_daily_spend)),
        ("Average per month", fmt::inr(f.avg_monthly_spend)),
        (
            "Rows",
            format!("{} ({} debits, {} credits)", f.rows, f.debits, f.credits),
        ),
    ];
    if let Some(d) = busiest {
        items.push(("Busiest weekday", d.to_string()));
    }
    if let Some(sh) = f.unnamed_share {
        items.push((
            "Spending with no category",
            format!("{} ({})", fmt::inr(f.unnamed_spend), fmt::percent(sh)),
        ));
    }
    if f.left_out > 0 {
        items.push(("Rows left out as own transfers", f.left_out.to_string()));
    }
    let mut s = String::from("<dl class=\"facts\">");
    for (k, v) in items {
        let _ = write!(s, "<div><dt>{k}</dt><dd>{}</dd></div>", esc(&v));
    }
    s.push_str("</dl>");
    s
}

fn figures(b: &Block) -> String {
    let f = &b.figures;
    let rate = fmt::rate(f.savings_rate);
    format!(
        "<dl class=\"figs\"><div><dt>Income</dt><dd>{}</dd></div><div><dt>Spent</dt><dd>{}</dd></div><div><dt>Left over</dt><dd>{}</dd></div><div><dt>Saved of income</dt><dd>{rate}</dd></div></dl>",
        fmt::inr(f.income),
        fmt::inr(f.spent),
        fmt::inr(f.net)
    )
}

fn ledger(a: &AccountReport, id: usize, colors: &Colors) -> String {
    let mut s = format!(
        "<div class=\"tools\"><label for=\"q{id}\">Find a transaction</label><input id=\"q{id}\" type=\"search\" placeholder=\"Swiggy, 2026-04, Food, team lunch…\" data-filter=\"t{id}\"><label class=\"chk\"><input type=\"checkbox\" data-spend=\"t{id}\"> Spending only</label><span class=\"count\" aria-live=\"polite\"></span></div>\
         <div class=\"scroll\"><table id=\"t{id}\" class=\"ledger\"><thead><tr><th>Date</th><th>Narration</th><th>Category</th><th class=\"n\">Debit</th><th class=\"n\">Credit</th><th class=\"n\">Balance</th></tr></thead><tbody>"
    );
    for l in &a.block.ledger {
        let (debit, credit) = if l.amount < 0 {
            (fmt::inr(-l.amount), String::new())
        } else {
            (String::new(), fmt::inr(l.amount))
        };
        let cat = l.category.as_deref().unwrap_or("");
        let merchant = l.merchant.as_deref().unwrap_or("");
        let tags = l.tags.join(", ");
        let chips: String = l
            .tags
            .iter()
            .map(|t| chip(t, colors))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            s,
            "<tr data-dr=\"{}\" data-s=\"{}\"><td class=\"d\">{}</td><td>{}{}{}</td><td>{}</td><td class=\"n\">{debit}</td><td class=\"n cr\">{credit}</td><td class=\"n\">{}</td></tr>",
            u8::from(l.amount < 0),
            esc(
                &format!("{} {} {} {} {}", l.date, l.narration, merchant, cat, tags).to_lowercase()
            ),
            l.date,
            esc(&l.narration),
            if merchant.is_empty() {
                String::new()
            } else {
                format!("<small>{}</small>", esc(merchant))
            },
            if tags.is_empty() {
                String::new()
            } else {
                format!("<small>{chips}</small>")
            },
            esc(cat),
            fmt::inr(l.balance)
        );
    }
    s.push_str("</tbody></table></div>");
    s
}

fn account_panel(a: &AccountReport, i: usize, colors: &Colors) -> String {
    let period = match (a.from, a.to) {
        (Some(x), Some(y)) => format!("{} to {}", fmt::date(x), fmt::date(y)),
        _ => "No transactions in this period".into(),
    };
    format!(
        "<section class=\"panel\" id=\"p{i}\" role=\"tabpanel\" aria-labelledby=\"tab{i}\" tabindex=\"0\">\
         <h2>{name}</h2>\
         <p class=\"lead\">{bank}, customer {cust}, account {acct}. {period}. The balance went from {open} to {close}.</p>\
         {figs}\
         <h3>Where the money went</h3>{spend}\
         <h3>Month by month</h3>{mc}{mt}\
         <h3>Habits</h3>{facts}{wk}\
         <h3>Biggest expenses</h3>{lg}\
         <h3>Top merchants</h3>{mer}\
         {tags}\
         <h3>All transactions</h3>{led}\
         </section>",
        name = esc(&a.name),
        bank = esc(&a.bank),
        cust = fmt::mask(&a.customer_id),
        acct = fmt::mask(&a.account_no),
        open = fmt::inr(a.opening),
        close = fmt::inr(a.closing),
        figs = figures(&a.block),
        spend = spend_section(&a.block),
        mc = months_chart(&a.block),
        mt = months_table(&a.block),
        facts = facts(&a.block),
        wk = weekdays(&a.block),
        lg = largest(&a.block),
        mer = merchants(&a.block),
        tags = tags(&a.block, colors),
        led = ledger(a, i, colors),
    )
}

fn outlook(r: &Report) -> String {
    let mut s = String::new();
    if let Some(p) = &r.month_pace {
        let _ = write!(
            s,
            "<p>This month so far: <b>{}</b>. At the same daily pace the month ends near <b>{}</b>.</p>",
            fmt::inr(p.spent_so_far),
            fmt::inr(p.projected)
        );
    }
    if let Some(y) = &r.year {
        let _ = write!(
            s,
            "<p>Financial year from {}: <b>{}</b> spent so far. Projected to 31 March: <b>{}</b>, using this month\u{2019}s pace and the average of the last three full months.</p>",
            fmt::date(y.fy_start),
            fmt::inr(y.spent_so_far),
            fmt::inr(y.projected)
        );
    }
    if let Some(b) = &r.runway {
        let dir = if b.monthly_net < 0 { "falls" } else { "grows" };
        let _ = write!(
            s,
            "<p>The balance is <b>{}</b>. At the recent average it {dir} by <b>{}</b> a month.",
            fmt::inr(r.balance),
            fmt::inr(b.monthly_net.abs())
        );
        match b.runway {
            Some(0) => s.push_str(" It runs out in less than a month."),
            Some(m) => {
                let _ = write!(s, " It runs out in about {m} months.");
            }
            None => {}
        }
        s.push_str("</p>");
        if let Some((d, v)) = b.balances.last() {
            let _ = write!(
                s,
                "<p>Six months ahead ({}): <b>{}</b>.</p>",
                fmt::month(*d),
                fmt::inr(*v)
            );
        }
    }
    if s.is_empty() {
        s = "<p class=\"quiet\">Projections need at least one full month before the latest transaction.</p>".into();
    }
    s
}

fn recurring(r: &Report) -> String {
    if r.recurring.is_empty() {
        return "<p class=\"quiet\">No merchant charged a similar amount in each of the last three full months.</p>".into();
    }
    let mut s = String::from(
        "<div class=\"scroll\"><table><thead><tr><th>Merchant</th><th class=\"n\">Usual amount</th><th>Last charged</th><th>Next expected</th></tr></thead><tbody>",
    );
    for c in &r.recurring {
        let _ = write!(
            s,
            "<tr><td>{}</td><td class=\"n\">{}</td><td>{}</td><td>{}</td></tr>",
            esc(&c.merchant),
            fmt::inr(c.amount),
            fmt::date(c.last_date),
            fmt::date(c.next_expected)
        );
    }
    s.push_str("</tbody></table></div>");
    s
}

fn accounts_table(r: &Report) -> String {
    let mut s = String::from(
        "<div class=\"scroll\"><table><thead><tr><th>Account</th><th class=\"n\">Opening</th><th class=\"n\">Closing</th><th class=\"n\">Income</th><th class=\"n\">Spent</th><th class=\"n\">Rows</th></tr></thead><tbody>",
    );
    for (i, a) in r.accounts.iter().enumerate() {
        let _ = write!(
            s,
            "<tr><td><a href=\"#p{}\" data-tab=\"{}\">{}</a></td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n cr\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            i + 1,
            i + 1,
            esc(&a.name),
            fmt::inr(a.opening),
            fmt::inr(a.closing),
            fmt::inr(a.block.figures.income),
            fmt::inr(a.block.figures.spent),
            a.block.figures.rows
        );
    }
    s.push_str("</tbody></table></div>");
    s
}

const MARK: &str = "<svg class=\"mark\" viewBox=\"0 0 64 64\" fill=\"none\" stroke-width=\"4.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M14 22V15a7 7 0 0 1 7-7h22a7 7 0 0 1 7 7v34a7 7 0 0 1-7 7H21a7 7 0 0 1-7-7V30\" stroke=\"#FAFAF9\"/><path d=\"M23 17v30\" stroke=\"#FAFAF9\"/><path d=\"M9 32h46\" stroke=\"#F4623A\"/></svg>";

const CSS: &str = r#"
:root{--gut:max(clamp(16px,4vw,48px),calc((100vw - 1240px)/2 + 48px));--ink:#111315;--ground:#FAFAF9;--step:#F0F0EC;--step2:#E6E6E1;--muted:#575B62;--ember:#F4623A;--credit:#1E7A4C;--r:6px}
*{box-sizing:border-box}
html{-webkit-text-size-adjust:100%}
body{margin:0;background:var(--ground);color:var(--ink);font:16px/1.55 Inter,system-ui,sans-serif;font-variant-numeric:tabular-nums}
h1,h2,h3,.figs dd,.hero b{font-family:"Space Grotesk",Inter,system-ui,sans-serif;font-weight:700;letter-spacing:-.02em;line-height:1.05;margin:0}
a{color:inherit}
:focus-visible{outline:3px solid var(--ember);outline-offset:2px}
.top{background:var(--ink);color:var(--ground);padding:28px var(--gut) 36px}
.brand{display:flex;align-items:center;gap:12px;font:700 20px "Space Grotesk",sans-serif}
.mark{width:36px;height:36px}
.hero{max-width:1144px;display:grid;grid-template-columns:minmax(0,1.3fr) minmax(0,1fr);gap:32px;align-items:end;margin-top:40px}
h1{font-size:clamp(34px,5vw,60px)}
.hero p{margin:14px 0 0;color:#C9CBD0;max-width:46ch}
.hero .net{font-size:clamp(40px,7vw,84px);font-family:"Space Grotesk",sans-serif;font-weight:700;letter-spacing:-.03em;line-height:1}
.hero .net small{display:block;font:400 16px Inter,sans-serif;letter-spacing:0;color:#C9CBD0;margin-bottom:8px}
nav{background:var(--step);padding:10px var(--gut);display:flex;gap:8px;overflow-x:auto}
nav button{white-space:nowrap;flex:none;font:inherit;border:0;border-radius:var(--r);padding:10px 16px;background:transparent;color:var(--ink);cursor:pointer;min-height:44px}
nav button:hover{background:var(--step2)}
nav button[aria-selected=true]{background:var(--ink);color:var(--ground)}
main{padding:0 var(--gut) 96px}
.panel{padding-top:56px;outline:none}
.js .panel[hidden]{display:none}
h2{font-size:clamp(28px,3.6vw,44px);margin-bottom:12px}
h3{font-size:24px;margin:56px 0 16px}
.lead{max-width:70ch;color:var(--muted);margin:0 0 28px}
.figs{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px;margin:0 0 8px}
.figs div,.facts div{background:var(--step);border-radius:var(--r);padding:18px 20px}
.figs dt,.facts dt{color:var(--muted);font-size:14px}
.figs dd{font-size:clamp(22px,2.6vw,32px);margin:6px 0 0;overflow-wrap:anywhere}
.facts{display:grid;grid-template-columns:repeat(auto-fit,minmax(220px,1fr));gap:12px;margin:0 0 24px}
.facts dd{margin:4px 0 0;font-weight:600}
.split{display:grid;grid-template-columns:minmax(0,320px) minmax(0,1fr);gap:40px;align-items:center;margin-bottom:16px}
.pie{width:100%;height:auto;max-width:320px}
.legend{list-style:none;margin:0;padding:0;display:grid;gap:4px}
.legend li{display:grid;grid-template-columns:14px minmax(0,1fr) auto 64px;gap:12px;align-items:center;padding:8px 12px;border-radius:var(--r)}
.legend li:nth-child(odd){background:var(--step)}
.legend i,.key i{width:14px;height:14px;border-radius:3px;display:inline-block}
.legend em,.hbars em{font-style:normal;color:var(--muted);text-align:right}
.key{color:var(--muted);font-size:14px}.key i{margin:0 6px 0 14px;vertical-align:-2px}.key i:first-child{margin-left:0}
details{margin-top:16px}summary{cursor:pointer;padding:10px 0;font-weight:600}
.scroll{overflow-x:auto}
table{border-collapse:collapse;width:100%;font-size:15px}
th{text-align:left;font-weight:600;color:var(--muted);padding:10px 12px;background:var(--step);white-space:nowrap}
td{padding:9px 12px;vertical-align:top}
td:first-child{white-space:nowrap}.ledger td:first-child{white-space:nowrap}
tbody tr:nth-child(even){background:#F5F5F2}
.n{text-align:right;white-space:nowrap}.cr{color:var(--credit)}.d{white-space:nowrap}
.tg{display:inline-flex;align-items:center;gap:6px}.tg i{width:10px;height:10px;border-radius:50%;display:inline-block}
td small{display:block;color:var(--muted);font-size:13px}
.ledger td:nth-child(2){min-width:280px;overflow-wrap:anywhere}
.bars text{font:12px Inter,sans-serif;fill:var(--muted)}
.hbars{list-style:none;margin:0 0 24px;padding:0;display:grid;gap:8px}
.hbars li{display:grid;grid-template-columns:100px minmax(80px,1fr) 130px 70px;gap:12px;align-items:center}
.hbars div{background:var(--step);height:16px;border-radius:3px}.hbars u{display:block;height:100%;background:var(--ink);border-radius:3px}
.hbars b{text-align:right}
.big{margin:0;padding:0;list-style:none;display:grid;gap:8px}
.big li{display:grid;grid-template-columns:150px minmax(0,1fr);gap:4px 20px;background:var(--step);border-radius:var(--r);padding:14px 18px}
.big b{font:700 22px "Space Grotesk",sans-serif;grid-row:span 2}.big span{overflow-wrap:anywhere}.big em{font-style:normal;color:var(--muted);font-size:14px}
.tools{display:flex;gap:16px;align-items:center;flex-wrap:wrap;margin-bottom:12px}
.tools label:not(.chk){position:absolute;left:-9999px}
.tools input[type=search]{font:inherit;padding:10px 14px;border:0;border-radius:var(--r);background:var(--step);min-width:min(100%,320px);min-height:44px;color:var(--ink)}
.chk{display:flex;gap:8px;align-items:center;min-height:44px}.count{color:var(--muted);font-size:14px}
p{max-width:75ch}.quiet{color:var(--muted)}
.notes li{margin-bottom:8px;max-width:75ch}
footer{background:var(--ink);color:#C9CBD0;padding:32px var(--gut);font-size:14px}
@media(max-width:480px){.figs{grid-template-columns:1fr}}
@media(max-width:760px){.hero,.split{grid-template-columns:1fr}.figs{grid-template-columns:1fr 1fr}.hbars li{grid-template-columns:84px 1fr 110px}.hbars em{display:none}.big li{grid-template-columns:1fr}.big b{grid-row:auto}.legend li{grid-template-columns:14px 1fr auto}.legend em{display:none}}
@media print{nav,.tools{display:none}.js .panel[hidden]{display:block}.panel{break-before:page;padding-top:24px}.top{-webkit-print-color-adjust:exact;print-color-adjust:exact}svg,.legend i,.hbars u{-webkit-print-color-adjust:exact;print-color-adjust:exact}details{display:none}tr{break-inside:avoid}}
@media(prefers-reduced-motion:no-preference){nav button{transition:background .15s}}
"#;

const JS: &str = r#"
(function(){
var d=document,tabs=[].slice.call(d.querySelectorAll('[role=tab]')),panels=[].slice.call(d.querySelectorAll('.panel'));
d.documentElement.classList.add('js');
function show(i,focus){tabs.forEach(function(t,j){t.setAttribute('aria-selected',j==i);t.tabIndex=j==i?0:-1});panels.forEach(function(p,j){p.hidden=j!=i});if(focus)tabs[i].focus();history.replaceState(null,'','#'+panels[i].id)}
tabs.forEach(function(t,i){t.addEventListener('click',function(){show(i)});t.addEventListener('keydown',function(e){var k=e.key,n=i;if(k=='ArrowRight')n=(i+1)%tabs.length;else if(k=='ArrowLeft')n=(i+tabs.length-1)%tabs.length;else if(k=='Home')n=0;else if(k=='End')n=tabs.length-1;else return;e.preventDefault();show(n,true)})});
[].forEach.call(d.querySelectorAll('[data-tab]'),function(a){a.addEventListener('click',function(e){e.preventDefault();show(+a.dataset.tab);scrollTo(0,0)})});
var start=0;panels.forEach(function(p,i){if('#'+p.id==location.hash)start=i});show(start);
function filter(id){var t=d.getElementById(id),q=d.querySelector('[data-filter='+id+']'),s=d.querySelector('[data-spend='+id+']'),c=q.parentNode.querySelector('.count'),w=q.value.toLowerCase().split(/\s+/).filter(Boolean),n=0,rows=t.tBodies[0].rows;
for(var i=0;i<rows.length;i++){var r=rows[i],h=r.dataset.s,ok=w.every(function(x){return h.indexOf(x)>-1})&&(!s.checked||r.dataset.dr=='1');r.hidden=!ok;if(ok)n++}
c.textContent=(q.value||s.checked)?n+' of '+rows.length+' rows':''}
[].forEach.call(d.querySelectorAll('[data-filter]'),function(q){var id=q.dataset.filter;q.addEventListener('input',function(){filter(id)});d.querySelector('[data-spend='+id+']').addEventListener('change',function(){filter(id)})});
})();
"#;

pub fn render(r: &Report, f: &Fonts) -> String {
    let f = format!(
        "@font-face{{font-family:Inter;font-weight:400;src:url(data:font/ttf;base64,{}) format('truetype')}}@font-face{{font-family:\"Space Grotesk\";font-weight:700;src:url(data:font/ttf;base64,{}) format('truetype')}}",
        base64(f.regular),
        base64(f.bold)
    );
    let fig = &r.all.figures;
    let net_label = if fig.net >= 0 {
        "Left over"
    } else {
        "Overspent by"
    };
    let mut h = String::new();
    let _ = write!(
        h,
        "<!doctype html><html lang=\"en-IN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Spending report, {}</title><style>{f}{CSS}</style></head><body>",
        esc(&r.period())
    );
    let _ = write!(
        h,
        "<header class=\"top\"><div class=\"brand\">{MARK}Bahi</div><div class=\"hero\"><div><h1>Spending report</h1><p>{} for {}. Made on {}. Moves between your own accounts are {}.</p></div><div class=\"net\"><small>{net_label}</small>{}</div></div></header>",
        esc(&r.scope),
        r.period(),
        fmt::date(r.generated),
        if r.counts_transfers {
            "counted"
        } else {
            "left out"
        },
        fmt::inr(fig.net.abs())
    );
    h.push_str("<nav role=\"tablist\" aria-label=\"Report sections\"><button role=\"tab\" id=\"tab0\" aria-controls=\"p0\" aria-selected=\"true\">Overview</button>");
    for (i, a) in r.accounts.iter().enumerate() {
        let _ = write!(
            h,
            "<button role=\"tab\" id=\"tab{0}\" aria-controls=\"p{0}\" aria-selected=\"false\">{1}</button>",
            i + 1,
            esc(&a.name)
        );
    }
    h.push_str("</nav><main>");
    let _ = write!(
        h,
        "<section class=\"panel\" id=\"p0\" role=\"tabpanel\" aria-labelledby=\"tab0\" tabindex=\"0\"><h2>Overview</h2><p class=\"lead\">{} accounts, {} rows, {}.</p>{}\
         <h3>Where the money went</h3>{}\
         <h3>Month by month</h3>{}{}\
         <h3>Habits</h3>{}{}\
         <h3>Biggest expenses</h3>{}\
         <h3>Top merchants</h3>{}{}\
         <h3>What may come next</h3>{}\
         <h3>Charges that repeat</h3>{}\
         <h3>Accounts</h3>{}\
         <h3>How to read this report</h3>{}</section>",
        r.accounts.len(),
        fig.rows,
        r.period(),
        figures(&r.all),
        spend_section(&r.all),
        months_chart(&r.all),
        months_table(&r.all),
        facts(&r.all),
        weekdays(&r.all),
        largest(&r.all),
        merchants(&r.all),
        tags(&r.all, &r.tag_colors),
        outlook(r),
        recurring(r),
        accounts_table(r),
        notes(r),
    );
    for (i, a) in r.accounts.iter().enumerate() {
        h.push_str(&account_panel(a, i + 1, &r.tag_colors));
    }
    let _ = write!(
        h,
        "</main><footer>Made by Bahi on {}. This file holds your data and needs no network. Customer IDs and account numbers show only their last four characters.</footer><script>{JS}</script></body></html>",
        fmt::date(r.generated)
    );
    h
}

fn notes(r: &Report) -> String {
    let transfers = if r.counts_transfers {
        "Moves between your own accounts are counted. A credit from your own account lowers spending, and a debit raises it."
    } else {
        "Moves between your own accounts are found by matching equal and opposite amounts within two days. They are left out of income and spending."
    };
    format!(
        "<ul class=\"notes\"><li>Amounts are in Indian rupees. Money in is a credit and money out is a debit.</li>\
         <li>A credit with no category, or in Income, counts as income. Every other row counts as spending. A refund in a spending category lowers spending.</li>\
         <li>{transfers}</li>\
         <li>Each statement row was checked against the bank\u{2019}s balance when it was imported.</li>\
         <li>Projections are estimates from recent months. They do not know about bills or income that have not happened yet.</li>\
         <li>Categories come from built-in rules and the rules you added. Rows with no category show as Uncategorized.</li></ul>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn page_is_self_contained_and_escaped() {
        let r = super::super::testdata::report();
        let page = render(
            &r,
            &Fonts {
                regular: b"abc",
                bold: b"def",
            },
        );
        assert!(page.starts_with("<!doctype html>"));
        assert!(page.contains("role=\"tabpanel\""));
        assert_eq!(page.matches("role=\"tab\"").count(), 3);
        // The narration "<b>" must not become markup.
        assert!(page.contains("&lt;b&gt;"));
        assert!(!page.contains("<b>\""));
        // Nothing is fetched.
        assert!(
            !page.contains("http://") && !page.contains("https://") && !page.contains("src=\"http")
        );
        // Account numbers are masked.
        assert!(!page.contains("50100111122223"));
        assert!(page.contains("XXXX2223"));
    }
}
