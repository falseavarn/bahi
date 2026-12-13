// Dev tool: import statements into a database. Usage: seed_db <db> <password> <files...>
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut st = bahi_core::store::Store::open(&a[1]).unwrap();
    for f in &a[3..] {
        let t = bahi_core::pdf::to_text(f, Some(&a[2]))
            .or_else(|_| bahi_core::pdf::to_text(f, None))
            .unwrap();
        let (bank, s) = bahi_core::bank::parse_any(&t).unwrap();
        let i = st.import(bank, &s, f).unwrap();
        println!("{}: {} added", bank.name(), i.added);
    }
    // Rows put in by other means (a test script) get their category and tags too.
    st.apply_rules(false).unwrap();
}
