# Data flow

All of this is built. `pdf::to_text` (PDF and password to text rows), `bank::parse_any` (detect, then the parser `hdfc`, `axis` or `idfc`: text to `Statement`) and `store::Store::import` (`Statement` to SQLite). `patterns::Categorizer` (narration to merchant and category, user rules from SQLite first) runs when rows are loaded. Category and tags are not stored on a row, except hand tags (`txn_tags`) and colors (`tag_colors`). Nothing leaves the computer.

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
  L --> S[Screens: overview, transactions, outlook, patterns, accounts]
  S -->|add or delete rule, set label| M2[Store]
  M2 --> L
```

Start-up: `splash::Boot::start` spawns a thread that runs `Store::open` and `Data::load`, then sends the result to `Boot` over a channel. `Boot` builds `App::new(db_path, store, data)` and delegates drawing to it.

Files: `crates/bahi-ui/src/main.rs` (shell and import jobs), `data.rs` (load), one file per screen.

## Export and backup

Store -> `export::collect` (categorize, match own transfers) -> `Report::build` (sums, projections) -> PDF, HTML, CSV writers. `export::data_toml` and `Store::backup` write TOML straight from the rows. `Store::restore` reads a backup, checks all of it, then adds rows through the same `import` path as a statement, so duplicates are skipped. Nothing leaves the computer.

## Tags

Hand tags: Transactions detail pane -> `Store::add_tag` -> `txn_tags`. Rule tags: `tag_rules` -> `TagRules::tags_for(narration)` in `export::collect`. Both reach `Tx::all_tags`, then the screens, reports and exports. A new tag gets a color in `Store::ensure_color` (`tags::suggest_color`), stored in `tag_colors`. A backup carries hand tags (by row key), tag rules and colors.
