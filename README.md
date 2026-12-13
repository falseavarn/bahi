# Bahi

Bahi is a desktop app that tracks personal expenses from bank statements. You import a PDF or TXT statement. Bahi reads it and stores it on your computer. It shows credits, debits, breakdowns and projections.

Bahi is open source (MIT). It is in early development, version 0.0.0. The name comes from "bahi-khata", the traditional Indian account book.

![Bahi icon](crates/bahi-ui/assets/icons/bahi-128.png)

## What works

* Import statements from HDFC, Axis and IDFC First, as PDF or TXT. Bahi asks for a password only when the PDF is locked, and does not save it.
* Bahi keys each account by bank, customer ID and account number. You can import a monthly and a yearly statement that overlap. Rows already stored are skipped.
* Bahi checks every row against the bank's balances and the total against the closing balance. An import that does not reconcile is rejected.
* About 110 built-in rules name common merchants (Swiggy, Zomato, Amazon and more). You can add your own regex rules, which run first.
* Breakdowns by day, week, month, year and financial year (April to March). Category and merchant totals. Month and financial-year projections. A balance projection. Charges that repeat.
* One category and any number of tags on each row (for example Food, tagged "team lunch"). Patterns name the merchant, and you can combine them. Rules take one or more patterns and give the category and tags through a flow of boxes that can branch on patterns or on conditions such as the amount. You can turn off, edit and restore the rules that come with the app. A hand change stays, and rules do not undo it.
* Moves between your own accounts are found and left out of spending and income.
* Five screens: Overview, Transactions, Outlook, Patterns, Accounts. Press Ctrl+1 to 5 to switch. Press Ctrl+O to import files.

* Export reports from the **Export and backup** button: a PDF report (summary, pie chart and expense list for each account), a self-contained HTML report with a tab for each account, expenses as CSV, and all data as TOML. PDF and HTML show only the last four characters of account numbers.
* Back up everything to `bahi_backup.toml`, and restore it on a fresh install. Restoring twice adds nothing. The backup has no passwords but has full account numbers, so keep it private.

Not built yet: other banks, a light theme, packaging, and a macOS icon file.

## Getting started

Bahi needs a stable Rust toolchain that supports edition 2024. Bahi was built and tested on Linux. Windows and macOS are not tested.

```sh
cargo run -p bahi-ui --release
```

Then drop statement files on the window, or press **Choose files**. The first start makes an empty database.

The database is at `$BAHI_DB` if you set it. Otherwise it is at `$XDG_DATA_HOME/bahi/bahi.db`, or `~/.local/share/bahi/bahi.db`.

## Privacy

Your statements and database stay on your computer. Bahi makes no network call. The database is not encrypted.

Real statements are private. The repository ignores `repo/`, `*.pdf` and `*.db`. Never commit a real statement, and do not put real statement text in tests or documents. Use made-up data.

## Development

```sh
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
```

The workspace has two crates:

* `crates/bahi-core` has the model, the PDF reader, the bank parsers, the patterns and rules, the SQLite store and the reports. It has no UI code.
* `crates/bahi-ui` has the egui app. It calls `bahi-core` and holds no business logic.

To add a bank, write one parser in `crates/bahi-core/src` that returns a `Statement`. Add the bank to `bank.rs` so it is detected from header text. A parser must reject a file that does not reconcile.

Some tests read real files. They are ignored by default. Each one names its environment variables in a comment above it. Run them with `cargo test -- --ignored`.

Two environment variables help to check screens without a screenshot tool. `BAHI_SCREEN=1..5` picks the screen. `BAHI_SHOT=file.ppm` saves one frame and exits.

## Place in falseavarn

Bahi is a falseavarn app. It owns its statements, accounts, transactions, patterns and rules. It shares no data with other apps. A budget app may read spending totals later. No contract exists yet.

Terms, Privacy and Support are on falseavarn.com.

## Documentation

* [Product record](PRODUCT.md)
* [Project context](docs/project-context.md)
* [Current state](docs/context.md)
* [Decisions](docs/decisions.md)
* [Data flow](docs/data_flow.md)

## License

MIT. See [LICENSE](LICENSE). The fonts in `crates/bahi-ui/assets/fonts` have their own SIL Open Font License notices in the same folder.
