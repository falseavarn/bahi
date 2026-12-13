# Data flow

All of this is built. `pdf::to_text` (PDF and password to text rows), `bank::parse_any` (detect, then the parser `hdfc`, `axis` or `idfc`: text to `Statement`) and `store::Store::import` (`Statement` to SQLite). `import` then calls `Store::apply_rules(false)` (`sorting.rs`): it builds a `rules::Sorter` from the stored patterns and rules and writes the category and tags of each row that is not edited. The merchant name is not stored. `Data::load` gets it from the same `Sorter`. Nothing leaves the computer.

```mermaid
flowchart LR
  F[PDF or TXT statement] -->|password if needed| P[Parser]
  P --> I[Store::import]
  I --> DB[(Local SQLite)]
  DB --> S[rules::Sorter: patterns and rules]
  S -->|category and tags of rows not edited| DB
  DB --> V[Screens, reports, projections]
```

## UI (built)

```mermaid
flowchart LR
  U[User: drop or choose file] --> J[Worker thread: pdf::to_text and bank::parse_any]
  J --> M[App::import: job in the queue]
  M --> L[Data::load: rows, Sorter, accounts]
  L --> S[Screens: overview, transactions, outlook, recurring, patterns, accounts]
  S -->|App::run: every change| M2[Job queue: worker thread and its Store]
  M2 --> L
```

Start-up: `splash::Boot::start` spawns a thread that runs `Store::open` and `Data::load`, then sends the result to `Boot` over a channel. `Boot` builds `App::new(db_path, store, data)` and delegates drawing to it.

Files: `crates/bahi-ui/src/main.rs` (shell and import jobs), `data.rs` (load), one file per screen.

## Export and backup

Store -> `export::collect` (stored category and tags, merchant from the `Sorter`, match own transfers) -> `Report::build` (sums, projections) -> PDF, HTML, CSV writers. `export::data_toml` and `Store::backup` write TOML straight from the rows. `Store::restore` reads a version 2 backup and checks all of it. It then adds colors, categories, patterns, rules and rows, and last the hand edits of edited rows. Rows use the same `import` path as a statement, so duplicates are skipped. Nothing leaves the computer.

## Category and tags of a row

Each row holds its own `category` and tags (`txn_tags`). Two sources write them:

1. Rules: `Store::apply_rules(false)` after an import or a change to patterns or rules. Edited rows stay as they are.
2. Hand: the Transactions screen -> `Store::apply_edits`. The row becomes `edited`. `Edit::Reset` runs the rules on the row: all of them on a row never edited, only the user's on an edited one.

"Apply rules to all rows" (`apply_rules(true)`) runs all rules on rows never edited, and only the user's rules on edited rows. `edited` stays set. A new tag gets a color in `Store::ensure_color`, stored in `tag_colors`.

## Edit mode (Transactions)

`transactions.rs` `Rows::cell` (Edit mode) reports `Change` values. Inline ones go into `State::pending_cat` and `pending_tags` (the cells show them at once). `transactions::tick` (every frame) waits until the person has paused for 1 s (the pointer on an edited row or an open menu counts as busy; leaving Edit mode or the screen, or "Save now", saves at once), builds `store::Edit` values and calls `App::save_edits`, which puts one job in the queue. The bulk card stages `Bulk` fields and runs the same path when Apply is pressed. "Run rules" sends `Edit::Reset` for the ticked rows, or `apply_rules(false)` when no row is ticked. `category_picker` and `tag_picker` (`patterns.rs`) save nothing. A new name is stored only when Apply or Save flow runs.

Search: `search::parse` reads the box into plain words and filters (`-amt:`, `-narration:` and others); `Query::matches` runs per row; `search::suggest` lists names and values for the word being typed.

## Categories, patterns, rules, tags (CRUD)

UI (`patterns.rs` dialogs and confirms) -> `Store` (`sorting.rs`) -> SQLite (`categories`, `pattern_groups`, `patterns`, `rules`, `tag_colors`, `txn_tags`, `txns`) -> `Data::load` on the worker thread -> `App::set_data`. The flow editor shows the number of rows at each box before you save (`rules::Probe`). "Make a rule" on the Transactions screen calls `State::start_rule`, which opens a new flow with a pattern and tags from the chosen rows, in a popup on the screen that asked (`patterns::popups`). "Make a pattern" calls `State::start_pattern`, which opens the pattern dialog. A label that exists adds the regexes to that pattern. "Add to pattern" opens the same dialog with the label of the chosen pattern.

`patterns.rs` `rule_editor` edits a flow of boxes (`rules::Step`) in the Rules list. It keeps a new pattern, category and tag in the form and saves them with the flow. `Store::set_rule_off` and `Store::restore_rule` change a system flow. `rules::Sorter` runs each flow from top to bottom. The pattern dialog lists the rows that its regexes match (`rules::Probe`). The edit mode of the Patterns tab calls `Store::combine_patterns`.

## Files on disk

All app files go in `paths::app_dir()` (`falseavarn/bahi` under the local app data folder): `bahi.db`. `BAHI_DB` overrides the database path for development. `Store::open` makes the tables and built-in rules in a new file, and refuses a file of an older version. Nothing leaves the computer.

## Recurring

`Data::load` gives `Data::version`. `recurring::show` (UI) calls `bahi_core::recurring::detect(Data::recurring_input(account), no excluded category, as_of)` when `(version, account)` changes. `recurring_input` pairs each row with its narration, so `detect` can name a row that has no merchant, and keeps the series in `State`. `State::reload` reads `Store::rec_groups`, `rec_assign` and `rec_rules`. Each series gets its group from `recurring::group_of`: a hand pick first, then the first matching rule, else none. Group, rule and hand-pick changes go straight to the `Store` (small tables, on the UI thread), then `State::reload` runs again. The series are not stored, so a new statement changes them at the next `Data::load`.

## Toasts

A change that works sets `App::done`. A failure sets `App::error`. `App::toasts` (`main.rs`) shows each as a toast at the bottom right on the next frame. An error toast stays until you close it. The export worker thread pushes its own toast.

## Job queue

All changes to the database go through `App::run` (`jobs.rs`). One worker thread with its own `Store` runs them in the order they were asked. After each job it runs `Data::load` and sends the result back. `App::finish_queue` shows the new data, then runs the follow-up of the screen (close a form, untick rows). When a job fails, the form stays open. `Store::on_progress` reports each step by name (`Progress::Task`) and the rows done (`Progress::Count`). `App::progress_card` lists the steps at the bottom left and keeps them for 4 s. The screens still read the store on the UI thread.
