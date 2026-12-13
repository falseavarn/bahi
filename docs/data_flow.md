# Data flow

All of this is built. `pdf::to_text` (PDF and password to text rows), `bank::parse_any` (detect, then the parser `hdfc`, `axis` or `idfc`: text to `Statement`) and `store::Store::import` (`Statement` to SQLite). `patterns::Categorizer` (narration to merchant and category; every stored pattern, yours first, then built-in, built with `Categorizer::from_all`; a tags-only pattern is skipped) runs when rows are loaded. Category and tags are not stored on a row, except hand tags (`txn_tags`) and colors (`tag_colors`). Nothing leaves the computer.

```mermaid
flowchart LR
  F[PDF or TXT statement] -->|password if needed| P[Parser]
  P --> A[Account by customer ID]
  P --> T[Transactions]
  R[Regex patterns] --> C[Categorizer]
  T --> C
  C --> DB[(Local SQLite)]
  DB --> V[Breakdowns and projections]
```

## UI (built)

```mermaid
flowchart LR
  U[User: drop or choose file] --> J[Worker thread: pdf::to_text and bank::parse_any]
  J --> M[App::finish_jobs: Store::import]
  M --> L[Data::load: rows, Categorizer, accounts]
  L --> S[Screens: overview, transactions, outlook, recurring, patterns, accounts]
  S -->|create, edit, delete category, pattern or tag; set label| M2[Store]
  M2 --> L
```

Start-up: `splash::Boot::start` spawns a thread that runs `Store::open` and `Data::load`, then sends the result to `Boot` over a channel. `Boot` builds `App::new(db_path, store, data)` and delegates drawing to it.

Files: `crates/bahi-ui/src/main.rs` (shell and import jobs), `data.rs` (load), one file per screen.

## Export and backup

Store -> `export::collect` (categorize, match own transfers) -> `Report::build` (sums, projections) -> PDF, HTML, CSV writers. `export::data_toml` and `Store::backup` write TOML straight from the rows. `Store::restore` reads a backup, checks all of it, then adds rows through the same `import` path as a statement, so duplicates are skipped. Nothing leaves the computer.

## Tags

Hand tags: Transactions detail pane -> `Store::add_tag` -> `txn_tags`. Pattern tags: `pattern_tags` joined to `patterns` (`Store::tag_rules`) -> `TagRules::tags_for(narration)` in `export::collect`. One pattern can add many tags, and a tag can have no pattern. Both reach `Tx::all_tags`, then the screens, reports and exports. A new tag gets a color in `Store::ensure_color` (`tags::suggest_color`), stored in `tag_colors`. A backup carries categories, patterns with their tags, hand tags (by row key) and colors.

## Edit mode (Transactions)

`transactions.rs` `Rows::cell` (Edit mode) reports `Change` values. Inline ones go into `State::pending_cat` and `pending_tags` (the cells show them at once). `transactions::tick` (every frame) waits until the person has paused for 1 s (the pointer on an edited row or an open menu counts as busy; leaving Edit mode or the screen, or "Save now", saves at once), builds `store::Edit` values and calls `App::save_edits`. That spawns a worker thread: it opens its own `Store`, runs `Store::apply_edits` in one transaction, runs `Data::load`, and sends the new `Data` back over `save_rx`. `App::finish_saves` swaps it in and calls `State::saved`. One save runs at a time. The bulk card stages `Bulk` fields and runs the same path when Apply is pressed. `export::collect` reads `Store::manual_categories` and lets it win over the pattern category. Inline create in `category_picker` and `tag_picker` (`patterns.rs`) saves the new name at once (`Store::add_category`, `Store::create_tag`) and reloads on the UI thread.

Search: `search::parse` reads the box into plain words and filters (`-amt:`, `-narration:` and others); `Query::matches` runs per row; `search::suggest` lists names and values for the word being typed.

## Categories, patterns, tags (CRUD)

UI (`patterns.rs` dialogs and confirms) -> `Store` (`add_category`, `rename_category`, `delete_category`, `add_pattern`, `update_pattern`, `delete_pattern`, `set_pattern_tags`, `set_tag_patterns`, `create_tag`, `rename_tag`, `delete_tag`) -> SQLite (`categories`, `patterns`, `pattern_tags`, `tag_colors`, `txn_tags`) -> `App::reload` -> `Data::load`. First open of an older database runs `Store::migrate` (version 1).

## Files on disk

All app files go in `paths::app_dir()` (`falseavarn/bahi` under the local app data folder): `bahi.db`, and the `.before-categories` copy that `Store::open` makes before the version 1 migration. `BAHI_DB` overrides the database path for development. Nothing leaves the computer.

## Recurring

`Data::load` gives `Data::version`. `recurring::show` (UI) calls `bahi_core::recurring::detect(Data::recurring_input(account), no excluded category, as_of)` when `(version, account)` changes. `recurring_input` pairs each row with its narration, so `detect` can name a row that has no merchant, and keeps the series in `State`. `State::reload` reads `Store::rec_groups`, `rec_assign` and `rec_rules`. Each series gets its group from `recurring::group_of`: a hand pick first, then the first matching rule, else none. Group, rule and hand-pick changes go straight to the `Store` (small tables, on the UI thread), then `State::reload` runs again. The series are not stored, so a new statement changes them at the next `Data::load`.
