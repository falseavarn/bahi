# Bahi record

Status (2026-12-11): Cargo workspace with two crates: `crates/bahi-core` (logic) and `crates/bahi-ui` (egui app, binary `bahi`).

Works:
* `pdf::to_text(path, password)` opens a PDF with `pdf_oxide` (pure Rust). It rebuilds one text line per visual row from span positions. It returns `NeedsPassword` or `WrongPassword` for a locked file.
* Parsers `hdfc::parse`, `axis::parse`, `idfc::parse` read that text. Each returns a `Statement` with rows in paise. Each checks every row against the balance change, and opening plus rows against closing.
* `bank::detect` finds the bank from header text. It returns `None` for no match or for more than one. `bank::parse_any` detects, then parses.
* `store::Store` (SQLite, `rusqlite` bundled): `import`, `accounts`, `set_label`, `txns`. An account is unique by bank, customer ID and account number. Importing the same rows again adds nothing, so a monthly and a yearly statement can overlap.
* `patterns`: `Categorizer` maps a narration to merchant and category. About 100 built-in rules are in `src/seed_patterns.tsv` (food, groceries, shopping, travel, fuel, subscriptions, bills, insurance, health, education, investments, loans, card bills, cash, interest, fees, transfers). User rules come first. The first match wins. Matching runs on the narration in capitals with spaces removed, because banks break words across lines.
* `Store` also keeps the user's patterns: `patterns`, `add_pattern` (checks the regex), `delete_pattern`. Built-in rules are not stored, so an app update can improve them.
* On the three real statements 661 of 803 debits match a rule (82%). The rest are mostly bank-named auto-debits and a few local payees. The user adds rules for those.
* `transfers::match_own` finds moves between the user's own accounts (see limits).
* `reports`: `breakdown` (day, week, month, year, financial year), `by_category`, `top_merchants`, `month_pace`, `trailing_average`, `year_projection`, `balance_projection` (with runway), `recurring`. Transfers are excluded by default. Credits in a spending category lower spending (refunds).
* Shared helpers in `lib.rs`: `push_row`, `check_total`, `first_ref`.
* Real files: HDFC 946 rows (with password), Axis 84 rows, IDFC First 75 rows. All reconcile.
* Real files import twice with 0 new rows the second time (946, 84, 75 rows).
* Tests: made-up text per parser (parse and wrong closing balance). One ignored test per bank on a real file: `BAHI_PDF` and `BAHI_PW` (HDFC), `BAHI_AXIS_PDF`, `BAHI_IDFC_PDF`.

Known limits:
* Own-account matching pairs a debit and a credit of equal amount in two accounts within 2 days. Only rows no merchant rule claimed take part. A coincidence (a friend pays back the same amount you sent to someone else) can pair wrongly. Matched rows show as "Own transfer" in Transactions. The Count transfers box includes them again.
* Outlook is only as good as that split: it takes averages of income and spending.
* The Overview table and chart ignore accounts with no rows in range. Years with no data do not show as empty periods.
* "Transfers" holds person-to-person payments and moves between the user's own accounts. It is the largest category. Reports must let the user mark own accounts, or they will count as spending.
* Category is not stored on a row. The caller runs the `Categorizer`. Changing a rule changes old rows at once.
* No per-row override yet.
* Short merchant words can match inside other words (for example a name with "Jio"). Test new rules on real narrations.
* Rows of one day keep the order of the first import. Importing a later statement first can change the order within a day.
* Statements must cover whole days. The row key counts repeats from the start of the day.
* The database is not encrypted. The UI picks the file path.
* IDFC First wrapped narration is joined with no space, because the bank breaks words. A narration can lose a space.
* Axis and IDFC First have no Chq/Ref column. `reference` is the first run of 10 or more digits in the narration, or empty.
* Axis assumes one table header for the whole file. IDFC First assumes the "Date No" header line.

UI (`bahi-ui`, run with `cargo run -p bahi-ui`; database at `$BAHI_DB` or `~/.local/share/bahi/bahi.db`):
* Five screens, Ctrl+1 to 5: Overview (bar chart, period table, categories, month and year projections), Transactions (search, filters, row detail, make a rule from a row), Outlook (recurring charges, balance projection), Patterns (your rules, rule tester, debits no rule matches yet, built-in list), Accounts (drop or choose PDF and TXT files, inline password prompt, account labels). Ctrl+O opens the file dialog.
* Import runs on a worker thread. The password is held only until the file is read.
* Look: FalseAvarn dark theme, Ember for the primary button and the current selection only, credits green, debits neutral, Indian digit grouping. Fonts: Inter, Space Grotesk (headings), JetBrains Mono (numbers), copied from Folio with their OFL notices.
* Icon: `logo.svg` (repo root) is the source mark, drawn by the founder. `crates/bahi-ui/assets/icons/` holds the FalseAvarn-style tile (`bahi.svg`: Obsidian tile, Canvas outline, Ember tie), a bolder `bahi-small.svg` for 16 to 32 px, the mark alone (`mark.svg`), PNGs from 16 to 1024 px, `icon.png` (256 px, used as the window icon) and `bahi.ico` (16, 32, 48, 256). No `.icns` yet.
* Dev hooks: `BAHI_SHOT=file.ppm` saves one frame and exits, `BAHI_SCREEN=1..5` picks the screen. `crates/bahi-core/examples/seed_db.rs` fills a test database from real PDFs.

Not built: export, per-row category override, light theme, DESIGN.md (`/impeccable document`), UI tests, packaging.

Open: open-source license. Registry and catalog entries.
