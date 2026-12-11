//! Dev tool: `export_all <db> <out dir>` writes every export format from a database.
//! The fonts come from the UI crate's assets.

use bahi_core::{
    export::{self, Fonts, Input, Report, csv, html, pdf},
    patterns::Categorizer,
    store::Store,
};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let (db, out) = (&args[1], &args[2]);
    let store = Store::open(db).map_err(|e| e.to_string())?;
    let user = store.patterns().map_err(|e| e.to_string())?;
    let cat = Categorizer::from_all(&user)?;
    let tag_rules = store.tag_rules().map_err(|e| e.to_string())?;
    let (txs, _) = export::collect(&store, &cat, &bahi_core::tags::TagRules::new(&tag_rules)?)?;
    let accounts = store.accounts().map_err(|e| e.to_string())?;
    let input = Input {
        accounts: &accounts,
        txs: &txs,
        patterns: &user,
        pattern_tags: &store.pattern_tags().map_err(|e| e.to_string())?,
        categories: &store
            .categories()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|c| c.0)
            .collect::<Vec<_>>(),
        tag_rules: &tag_rules,
        tag_colors: &store.tag_colors().map_err(|e| e.to_string())?,
        exclude: vec!["Transfers".into()],
        account: None,
        range: None,
        today: chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
    };
    let fonts = Fonts {
        regular: include_bytes!("../../bahi-ui/assets/fonts/Inter-Regular.ttf"),
        bold: include_bytes!("../../bahi-ui/assets/fonts/SpaceGrotesk-Bold.ttf"),
    };
    let r = Report::build(&input);
    let w = |name: &str, bytes: &[u8]| {
        std::fs::write(format!("{out}/{name}"), bytes).map_err(|e| e.to_string())
    };
    w("report.pdf", &pdf::render(&r, &fonts)?)?;
    w("report.html", html::render(&r, &fonts).as_bytes())?;
    w("expenses.csv", csv::expenses(&r).as_bytes())?;
    w("data.toml", export::data_toml(&input)?.as_bytes())?;
    w(
        "bahi_backup.toml",
        store.backup(input.today)?.to_toml()?.as_bytes(),
    )?;
    // A backup must restore into an empty store and give the same backup back.
    let text =
        std::fs::read_to_string(format!("{out}/bahi_backup.toml")).map_err(|e| e.to_string())?;
    let mut fresh = Store::in_memory().map_err(|e| e.to_string())?;
    let done = fresh.restore(&bahi_core::backup::Backup::from_toml(&text)?)?;
    let same = fresh.backup(input.today)? == store.backup(input.today)?;
    println!("restored {done:?}; identical to the original: {same}");
    Ok(())
}
