# Bahi record

Status (2026-12-11): working app, 0.0.0, early development. Cargo workspace with two crates: `crates/bahi-core` (logic, no UI code) and `crates/bahi-ui` (egui app, binary `bahi`). Commits are by `kyberplateu`. No remote, nothing pushed.

## Resume here

* Verify: `cargo test --workspace` (59 core tests and 1 UI test pass, 4 real-file tests are ignored), `cargo clippy --workspace --all-targets` (0 warnings), `cargo fmt`.
* Run: `cargo run -p bahi-ui --release`. Real test data: `target/ui-test.db` (git-ignored, made with `seed_db` from the PDFs in `repo/`). Use a copy, for example `BAHI_DB=/some/copy.db`.
* Core modules (`crates/bahi-core/src`): `pdf`, `hdfc`, `axis`, `idfc`, `bank` (statements), `store` (SQLite), `patterns` + `seed_patterns.tsv`, `tags`, `transfers`, `reports`, `export/` (`mod` model and sums, `pdf`, `html`, `csv`, `fmt`), `backup`.
* UI files (`crates/bahi-ui/src`): `main` (shell, import jobs), `data` (load), `theme`, `overview`, `transactions`, `outlook`, `patterns`, `accounts`, `export`.
* Rules for work here: UI work needs the skills `impeccable`, `frontend-design:frontend-design` and `ui-ux-pro-max`. Commit only when the founder asks, as `kyberplateu <kyberplateu@proton.me>` with no Claude trailer (use bash, not zsh, for a commit helper function). Never write a statement password to a file. Never commit `repo/`, PDFs or DBs. Docs use ASD-STE100 plain English. Keep this file, `decisions.md` and `data_flow.md` current.
* Next ideas, none started: per-row category override and a "not a transfer" override; window and taskbar check of the 16 px icon; `.icns` for macOS; `/impeccable document` for DESIGN.md; UI tests; packaging; add Bahi to the app registry (`.claude/skills/know-how/references/app-registry.md`) and the site catalog (`FalseAvarn/src/data.ts`, token Ember); a Bahi section in the Privacy Policy on falseavarn.com before release; a PDF swatch for tag colors; a rename or merge of tags; why "Recurring charges" finds nothing on the founder's data (not investigated).

Works:
* Splash (`splash.rs`): `Boot` is the eframe app. The window starts small and borderless (420 by 240) and the card fills it (logo, "Bahi", "Loading your data…", Ember bar, "by falseavarn") for at least 2 s while a worker thread opens the store and loads `Data`. Then it turns the same window into the app window (title bar, 1280 by 820, minimum 960 by 600) and passes every frame to `App`. On a failed open the title bar returns, so the window can close. A failed open shows the error on the card.
* `pdf::to_text(path, password)` opens a PDF with `pdf_oxide` (pure Rust). It rebuilds one text line per visual row from span positions. It returns `NeedsPassword` or `WrongPassword` for a locked file.
* Parsers `hdfc::parse`, `axis::parse`, `idfc::parse` read that text. Each returns a `Statement` with rows in paise. Each checks every row against the balance change, and opening plus rows against closing.
* `bank::detect` finds the bank from header text. It returns `None` for no match or for more than one. `bank::parse_any` detects, then parses.
* `store::Store` (SQLite, `rusqlite` bundled): `import`, `accounts`, `set_label`, `txns`. An account is unique by bank, customer ID and account number. Importing the same rows again adds nothing, so a monthly and a yearly statement can overlap.
* `patterns`: `Categorizer` maps a narration to merchant and category. About 100 built-in rules are in `src/seed_patterns.tsv` (food, groceries, shopping, travel, fuel, subscriptions, bills, insurance, health, education, investments, loans, card bills, cash, interest, fees, transfers). User rules come first. The first match wins. Matching runs on the narration in capitals with spaces removed, because banks break words across lines.
* `Store` also keeps tags (`add_tag`, `remove_tag`, `manual_tags`, `tag_rules`, `add_tag_rule`, `tag_colors`, `set_tag_color`), `backup` and `restore`, and the user's patterns: `patterns`, `add_pattern` (checks the regex), `delete_pattern`. Built-in rules are not stored, so an app update can improve them.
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
* Components: `fastframe-ui` 0.20.0 (git dependency, tag `v0.20.0`, MIT, stock egui 0.38). It draws buttons, the checkbox, dropdowns (`Combobox`), segmented buttons (`ButtonGroup`), text fields (`Input`), all tables (`Table`) and the export window (`Dialog`). Helpers are in `theme.rs`: `look`, `primary_button`, `dropdown`, `choice`, `mono_input` (regex fields: `Input` has no font option), `table`, `table_rows`, `num`. Table column widths are kept in egui memory by `theme::table`. Still egui: the labels, the chart, the nav panel, the tag chips, `StripBuilder` and `DragValue`.
* Look: FalseAvarn dark theme, Ember for the primary button and the current selection only (nav item, selected segment), credits green, debits neutral, Indian digit grouping. Fonts: Inter, Space Grotesk (headings), JetBrains Mono (numbers), copied from Folio with their OFL notices.
* Icon: `logo.svg` (repo root) is the source mark, drawn by the founder. `crates/bahi-ui/assets/icons/` holds the FalseAvarn-style tile (`bahi.svg`: Obsidian tile, Canvas outline, Ember tie), a bolder `bahi-small.svg` for 16 to 32 px, the mark alone (`mark.svg`), PNGs from 16 to 1024 px, `icon.png` (256 px, used as the window icon) and `bahi.ico` (16, 32, 48, 256). No `.icns` yet.
* Project files: `LICENSE` (MIT, copyright FalseAvarn, 2026) and `README.md`. The workspace sets `license = "MIT"`. The OFL font notices stay beside the fonts.
* Export and backup (`bahi_core::export`, `bahi_core::backup`, UI window `export.rs`, opened by "Export and backup" in the top bar):
  * `Report::build` does the sums once. PDF, HTML and CSV only lay them out. It follows the top-bar account and "Count transfers", plus an optional calendar year.
  * PDF: A4, embedded Inter and Space Grotesk Bold (they have the rupee sign), a pie chart per account, an expense list per account. HTML: one self-contained page with a tab per account, SVG charts, a search box on the rows, print styles. CSV: expenses only. TOML: all user data with merchant and category per row.
  * PDF and HTML show only the last 4 characters of customer ID and account number. TOML and backup keep them in full.
  * `bahi_backup.toml`: accounts with rows, user patterns, hand tags, tag rules and tag colors. "Restore from backup" (or dropping a `.toml` file on the window) adds what is missing and skips duplicates. A bad file changes nothing.
* Tags (`bahi_core::tags`): free labels on a row beside its category (Food, tag "team lunch"). A row can have many. Two sources: tags added by hand (table `txn_tags`, kept by row id) and tag rules (table `tag_rules`, regex to tag, applied to all rows old and new). Tags are lower case, 1 to 40 characters, no comma. `tags::PRESETS` holds 16 ideas (team lunch, work, reimbursable...). They are only suggestions, shown as buttons on the Transactions detail pane and the Patterns screen.
* Tag colors (table `tag_colors`, `tags::COLORS`): 12 preset colors plus any color from the picker (Patterns screen, "Tags and colors", click a dot). A new tag, by hand or by rule, gets the next unused preset (`tags::suggest_color`), so tags are never plain. Colors show as dots on Transactions and as swatches in the HTML report (the PDF has none). Backups keep colors, and a restore keeps a color already chosen on that install.
* Patterns screen prompts: each group of uncategorized debits is a card with a merchant guess, a category list (or "New category..."), optional tags, and Add rule, Edit regex, Skip. Add rule makes a user pattern with the group's regex. Skip lasts for the session.
* Reports and exports show spending per tag (a row with two tags counts under both). CSV has a tags column. Backup keeps hand tags and tag rules. Restore finds each row by date, amount, balance and repeat count.
* Dev hooks: `BAHI_SELECT=n` selects a row on Transactions. `BAHI_EXPORT=1` opens the export window. Example `export_all <db> <dir>` writes every format and checks that a backup restores identically.
* Dev hooks: `BAHI_SHOT=file.ppm` saves one frame and exits, `BAHI_SCREEN=1..5` picks the screen. `crates/bahi-core/examples/seed_db.rs` fills a test database from real PDFs.

Not built: per-row category override, tag rename or merge, light theme, DESIGN.md (`/impeccable document`), UI tests, packaging, macOS icon file.

Open: registry and catalog entries on falseavarn.com. A Bahi section in the Privacy Policy before release.
