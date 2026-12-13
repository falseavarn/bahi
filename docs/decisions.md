# Decisions

## 2026-12-11: Name Bahi, color Ember `#F4623A` (proposed)

Reason: Bahi comes from "bahi-khata", the traditional Indian account book. No other app uses it. Founder chose it on 2026-12-11. Ember is far from the colors in use (Prism, Dawn, Iris, Radish, Moss, Obsidian).
Rejected: Kharcha and Hisaab (founder asked for other names), Paisa, Rokad, Khata, Lekha, Ledger (used in the catalog), Tally (used by the group-split app), Indigo `#5B7CFA` (too near Iris and Prism).
Status: name chosen. Color Ember still needs confirmation.

## 2026-12-11: UI toolkit is egui; the app is open source

Reason: founder instruction. egui matches Folio.
Rejected: Tauri.
Open: the license.

## 2026-12-11: Color Ember confirmed

Reason: founder confirmation.

## 2026-12-11: Direction comes from the balance change

Reason: the HDFC text has two amount columns, and the text layout can lose the column. The balance change always shows debit or credit. It also catches missed rows.
Rejected: read the column by position.

## 2026-12-11: Parsers take text, not PDF

Reason: keeps parsers testable and small. The PDF crate is still open.

## 2026-12-11: Two layers, core and UI

Reason: founder instruction. `bahi-core` holds the model, parsers, patterns, storage and reports. It has no UI code. A second crate (`bahi-ui`, egui) holds the screens and calls core. Not yet created.
Rule for UI work: load the skills `impeccable`, `frontend-design:frontend-design` and `ui-ux-pro-max` before any UI change.

## 2026-12-11: Use pdf_oxide to read PDFs

Reason: pure Rust, MIT or Apache-2.0, opens password PDFs, and gives span positions. It gave the same 946 reconciled rows as `pdftotext` on the HDFC file. Needs no native library, so an open-source desktop build stays simple.
Rejected: `pdftotext` (external program), `pdfium-render` (needs a native library). `lopdf` and `pdf-extract` were not tested, because `pdf_oxide` met all needs.

## 2026-12-11: One parser per bank, shared row check

Reason: layouts differ (narration above, below or around the date line; date formats; amount grouping). The balance-change check and the closing-balance check are the same for every bank, so they live in `lib.rs`.
Rejected: one generic table parser. It would need per-bank rules anyway and would hide row errors.

## 2026-12-11: IDFC First wrapped narration joins with no space

Reason: the bank breaks words across lines (for example "S" and "BIN"). A space would split words.
Cost: a narration can lose a real space. Patterns must not depend on one.

## 2026-12-11: Detect the bank from header text only

Reason: narrations can name other banks (an Axis row can say "HDFC"). Each bank has header text that the others lack. No match or two matches gives an error, never a guess.

## 2026-12-11: Row key is account, date, amount, balance and repeat number

Reason: monthly and yearly statements overlap, so a re-import must add nothing. A first key without the repeat number dropped 2 real HDFC rows and 2 real IDFC First rows. A debit, a refund and the same debit again on one day share date, amount and balance.
Rejected: key with narration (wrapped text differs between layouts), key with reference (Axis and IDFC First have none).
Note: inserts use `ON CONFLICT DO NOTHING`. `OR IGNORE` also hides NOT NULL errors, and it did hide one while this was built.

## 2026-12-11: Account is unique by bank, customer ID and account number

Reason: founder wants the customer ID as the key for a bank account. One customer can hold several accounts in one bank, so the account number is part of the key.

## 2026-12-11: Match patterns on capitals with spaces removed

Reason: IDFC First and HDFC break words across lines ("PAID VIA CR ED", "CRE D"). Matching on the plain text would miss them. Patterns are written without spaces.
Rejected: fix the spacing when parsing. The parsers cannot know where a real space was.

## 2026-12-11: Built-in rules live in the app, user rules live in the database

Reason: an app update can improve built-in rules without touching user data. User rules come first, so the user can override a built-in rule.
Rejected: copy the built-in rules into the database at first start. Updates would need a merge.

## 2026-12-11: Built-in rules hold no personal names

Reason: the app is open source. Rules cover merchants only. A person, a landlord or an employer is a user rule.

## 2026-12-11: Category is computed, not stored on the row

Reason: changing a rule then fixes all old rows with no migration. About 1000 rows a year is fast to match.
Cost: no per-row override. Add a row-override table when the UI needs it.

## 2026-12-11: UI is an Operate surface in the FalseAvarn dark language

Reason: power user, dense data, daily use. One face per role (Inter text, JetBrains Mono numbers, Space Grotesk for screen titles). Ember only on the primary button and the current selection. Credits green with a plus sign, debits neutral with a minus sign.
Rejected: web-style glassmorphism dashboard (suggested by the UI search for "finance dashboard"), a hero metric strip, cards for each panel.

## 2026-12-11: Import runs on a worker thread, store writes on the UI thread

Reason: a year of HDFC PDF takes about a second to read. `Store` is not shared across threads.

## 2026-12-11: Rules are tested in the form, and the unmatched list suggests regexes

Reason: power users write regex. Seeing "this matches the sample" and "today it is X" avoids a bad rule. `patterns::suggest` in core builds the starting regex.

## 2026-12-11: Dev screenshot hook in the app

Reason: lets the screens be checked without a screenshot tool on Wayland. Env vars only, no UI.
Cost: about 20 lines in `main.rs`. Remove when UI tests exist.

## 2026-12-11: Match own-account moves by amount and date, not by narration

Reason: banks word the two sides differently, and some say nothing about the other account. Equal amount, opposite sign, different account, within 2 days is reliable once merchant-categorized rows are left out. On the founder's data it moved about ₹10 lakh out of Uncategorized.
Rejected: matching on account numbers or names in the narration (rarely present). A review step for each pair (too much work for a first cut; the Transactions screen shows the matches).
Cost: a rare false pair. Add a "not a transfer" override when the UI gets per-row overrides.

## 2026-12-11: NEFT and RTGS credits are not person transfers

Reason: the first seed rule `^NEFT` hid salary and broker payouts, so income read as ₹17.6 lakh instead of ₹49.4 lakh over 12 months. Only debits (`^NEFTDR`, `^RTGSDR`) count as person transfers. Found by looking at the Overview screen, not by a test; a test now covers it.

## 2026-12-11: Logo is a monoline ledger with one Ember tie, on the FalseAvarn tile

Reason: matches Folio and Tally (Obsidian tile with 22% corner radius, round-capped strokes, Canvas plus one identity color). The tie is the cloth tie of a bahi-khata.
Small sizes use a separate file (`bahi-small.svg`, larger mark, smaller radius) because the stroke is under 1 px at 16 px. At 16 px the mark is still faint. Check again if the taskbar looks muddy.
Rejected: black strokes (the source file) on the tile, because FalseAvarn icons use Canvas on Obsidian.

## 2026-12-11: MIT license, copyright FalseAvarn

Reason: founder instruction. MIT is short and permissive. The publisher name matches the organization rule (the publisher is "FalseAvarn").
The bundled fonts keep their own SIL OFL notices.
Rejected: Apache-2.0 (patent clause not needed for this app).

## 2026-12-11: Exports share one report model, and backup shares the TOML layout

Reason: one `Report::build` keeps PDF, HTML and CSV in agreement. The data export and the backup use one TOML layout (the export adds merchant, category and a summary, which a restore ignores), so there is one schema to keep.
PDF is drawn with `pdf_oxide`'s writer, which is already a dependency, so no new PDF crate. New dependencies: `serde` and `toml`, because a hand-written TOML reader would be a risk for a restore.
Reports can be shared, so PDF and HTML mask IDs. The user's own TOML files keep them in full, and the window says so.
Fonts are passed in by the UI (`Fonts`), so `bahi-core` holds no assets.
Rejected: Ember on the export buttons (Ember stays for the one primary action on a screen). A CSV with transfers (CSV is "expenses only").

## 2026-12-11: Tags are separate from categories, and auto-tagging has its own rules

Reason: a category answers "what kind of spending" and has one value. A tag answers "for what" and can repeat (team lunch, trip, reimbursable). Putting tags in the pattern rules would tie tagging to the first-match-wins category rule. Tag rules apply on their own, so one row can get many tags.
Hand tags are stored by row id. A backup stores them by the row key (date, amount, balance, repeat count), as import does, so ids can change on restore.
Preset tags are suggestions only. No rule or tag is created until the user picks one.
Rejected: tags on built-in rules (no personal names or purposes belong in built-ins).

## 2026-12-11: Tags get an automatic color, the user can change it

Reason: the founder asked for a suggested color when a tag is made. The store picks it (first unused preset, else the least used), so every path that makes a tag (hand, rule, prompt, restore) behaves the same. A restore sets backed-up colors first, so it does not overwrite them with new suggestions.
Rejected: no color until the user picks one (tags look the same and the choice is easy to forget). Colors in the PDF tag table (swatches need the row positions, which change at page breaks).

## 2026-12-11: Splash is a card in the main window, with a 2 s minimum

Reason: the founder asked for a simple centered rectangle with the logo, the name, a loading state and the byline "by falseavarn". The database opens on a worker thread (`splash::Boot`), so the card is real loading, not a fake. The minimum time stops a flash on a fast start.
Rejected: a separate borderless window (more window code for the same look). Image loader crates (the card draws the PNG as a texture).

## 2026-12-11: Splash and app share one window

Reason: the founder saw a second window behind the splash. The window now starts as the small borderless splash and grows into the app window with viewport commands, so only one window ever exists.
Rejected: a second splash window (it caused the extra window). Rejected: a hidden main window (it still shows in the taskbar).
Limit: the position is left to the window manager, so the splash may not sit at the exact screen center (Wayland ignores window positions).

## 2026-12-11: Overview table columns follow the pane width

Reason: fixed columns (570 px) were wider than the left pane at small window sizes, and the right pane did not follow when the window shrank. The three money columns now take 60 to 140 px from the available width, and all columns clip.
Limit: a long amount can be cut off in a narrow window. Not yet checked by resizing.

## 2026-12-11: Use FastFrame components for the UI controls

Reason: the founder wants ready-made, themed components. FastFrame is MIT, targets egui 0.38 (same as Bahi) and needs no egui or winit fork. `theme::look` maps the FalseAvarn colors onto it with `Colors::from_base`, so Ember stays the accent.
It is a git dependency (tag `v0.20.0`), not on crates.io. The README says the API can change. Pin the tag and read the changelog before a bump.
Rejected: a UI rewrite in Slint or Iced (full rewrite, no gain). Only egui plus small crates (less polish, more hand-made widgets).
Limits: `Input` has no font option, so regex fields use `theme::mono_input` (an egui `TextEdit` in a matching frame). Not yet checked by resizing the window or clicking through every screen.
The entry "Overview table columns follow the pane width" is superseded: the Overview table is now a FastFrame `Table` with a filling last column.

## 2026-12-12: Patterns screen becomes Categories

Reason: the founder said a pattern is only a rule, and the real subject is categories. The screen groups all patterns (built-in and yours) by category, with a switch to group by pattern, a separate Tags tab and an Unclassified tab for debits and credits. Adding a pattern moved to a dialog (category list, tag multi-select, a color per new tag). The top bar became per screen. Export moved to Accounts.
Wide windows use `theme::masonry` columns, because one narrow column left most of a 2560 px window empty.
Rejected: keeping the left form (it took the screen for a rarely used action). Showing the account filter on Categories (patterns do not depend on an account).
Limit: the tag color choice on the Transactions "Add tag" field is not added yet.

## 2026-12-12: Categories screen tabs, stack and delete prompt

Reason: the founder asked for a Patterns tab instead of a group-by switch, tags that only pick existing patterns, an Unclassified list that works like a stack of tasks, a prompt on every delete, and screen titles in the top bar.
The stack shows one group at a time. Skip moves it to the back (rank, this session only). The old per-group "N rows" dialog is gone, because the rows of the top group are always shown beside it.
Rejected: a long list of cards for Unclassified (too much data at once).

## 2026-12-12: Full CRUD for categories, patterns and tags

Reason: the founder asked for create, read, update and delete of all three, with these links: one category has many patterns, a pattern is in one category only, a pattern adds many tags, and a pattern is optional for a tag (needed only for auto-tagging).
Decision: categories are a table, so an empty category can exist. A pattern has one category or none. A pattern with no category only adds tags. Tags link to patterns in `pattern_tags`. The separate `tag_rules` table is gone: a tag rule is now a tag on a pattern. Version 1 migration keeps old data and writes a `.before-categories` copy of the database first.
Decision: built-in patterns are stored in the `patterns` table (flag `builtin`), so they can be edited and deleted like yours. Editing one makes it yours. `restore_builtins` adds back any that are missing.
This supersedes the entry "Built-in rules are not stored, so an app update can improve them". Limit: a later app update does not change a built-in pattern that is already stored. A new built-in pattern is added only when the user presses Restore built-in patterns (and by the migration).
Decision: deleting a category deletes its patterns (after a prompt that says how many). Renaming a tag to an existing tag merges the two.
Rejected: keeping built-ins out of the database and adding "overrides" (two sources of truth). Moving patterns to the "no category" state on category delete (hides rows from Unclassified in a confusing way).
Limit: not yet clicked through by hand: edit and delete confirms, the tag dialog save, the restore button.

## 2026-12-12: Categories tab becomes master and detail

Reason: the card grid showed about 150 repeated Edit and Delete pairs, ragged columns, and regexes louder than labels. At 2560 px it was five dense columns.
Decision: a category list on the left and the patterns of one category on the right, one column header, quiet rows, Edit and Delete only on hover, category actions in one menu with Delete last. `theme::masonry` was removed because nothing used it.
Limit: Edit and Delete appear on hover only, so there is no touch path yet. Keyboard path added 2026-12-12 (see `patterns::Nav`): arrow keys move a cursor row with an Ember bar, E or Enter edits, Delete or Backspace asks to delete. Same keys on Categories, Patterns and Tags lists. Not yet checked by pressing keys in a live window.

## 2026-12-12: Categories attach and detach patterns; patterns are managed on the Patterns tab

Reason: the founder wants pattern create, edit and delete only on the Patterns tab, and the Categories tab only to attach or detach patterns, with quick actions. Category actions sit next to the category name.
Decision: `Store::set_pattern_category` moves a pattern in one step (a built-in that moves becomes the user's). Detach sets the category to none. Detach has no confirm. The Add pattern button and the Edit and Delete actions left the category pane. This narrows the entry "Categories tab becomes master and detail". The Unclassified stack still creates patterns, because it exists to finish a group.
Limit: not yet checked by clicking Attach or Detach in a live window.

## 2026-12-12: A pattern stands alone; tab actions live inside tabs

Reason: the founder said a pattern needs no category or tag, and that each tab's New button belongs inside the tab, not in the top bar. The "Statements run to" date moved from the top bar to Accounts.
Decision: the pattern dialog and the Unclassified card need only a label (and a valid regex). A group on the stack counts as done when a pattern with no category matches its sample, so it leaves the stack and the category can be attached later. Such a pattern does not categorize rows until it gets a category.
Limit: not yet checked by adding a category-less pattern in a live window.

## 2026-12-12: Icon rail and search in dropdowns

Reason: the founder asked for a tidier sidebar in the VS Code layout with an icon library, and for search in every category, tag and pattern dropdown.
Decision: the 184 px text sidebar became a 52 px activity-bar rail. Icons come from `egui-phosphor` 0.15 (Regular, MIT, egui 0.38). The "Bahi" wordmark and the footer hints left the rail; the shortcut and the "stays on this computer" note are tooltips. Accounts uses the wallet icon, because the bank glyph rendered as a blank "0" in this font build.
Every FastFrame combobox already filters as you type. Placeholders now say "Search ...", matches are highlighted, and an empty result says "No match".
Limit: icons only, no side panel with sub-items. The shortcut keys are not shown without a hover.

## 2026-12-12: "Where it went" has three views

Reason: the founder asked for more ways to show it, with a toggle. Bars stay the default. Donut and Treemap use eight muted hues (Ember first) and group the rest as a grey "Other", so colors stay readable. Both are drawn with the egui painter, no chart crate. The treemap splits a rectangle in two groups of near equal size, so shapes are not strictly square.
Limit: the choice is not saved between runs. Colors are by rank, so a category can change color when the ranking changes.

## 2026-12-12: Overview right panel is resizable

Reason: the founder asked for it. The fixed 330 px strip cell became an egui right `Panel` with a drag handle (260 to 760 px, default 330) and a vertical scroll. egui keeps the width while the app runs.
Replaces the `StripBuilder` layout of that screen. Limit: the width is not saved between runs. Not yet dragged in a live window.

## 2026-12-12: Splash is a card in a transparent full-size window

Reason: the founder saw the main window land with its top-left corner at the screen center. The old splash was a small window that grew; on Wayland the compositor chooses the position, the app cannot set it, and a resize keeps the top-left corner in place.
Decision: the window opens at the app size (1280 by 820), borderless and transparent, with the splash card drawn in its middle. Nothing resizes, so the compositor centers it when it maps. This supersedes "the window starts as the small borderless splash and grows into the app window".
Rejected: calling `center_on_screen` after the grow (no effect on Wayland). A second window for the app (the founder did not want two windows).
Limits: during the 2 s splash the transparent area still takes mouse clicks. A screen smaller than 1280 by 820 clips the window as before. Not yet seen on a real Wayland desktop after this change.

## 2026-12-12: Release prep

Reason: the founder asked for one app folder, an About dialog, and release targets for Windows and Linux.
Decision: data folder is `falseavarn/bahi` under the local app data folder (`dirs::data_local_dir`), and the old `bahi` folder moves there once. This supersedes the old path `$XDG_DATA_HOME/bahi`. Targets: Linux x86_64 (`.deb`, `.tar.gz`) and Windows x86_64 (portable `.zip`, per-user Inno Setup installer). Distribution starts with GitHub Releases and a page on falseavarn.com; Flathub and winget come next. No auto-update, because Bahi sends nothing out. App id is `com.falseavarn.bahi`.
Rejected: an AppImage and macOS builds for now (more setup, no request). Code signing is not done; Windows SmartScreen will warn until it is.
Limits: the workflow and the Windows build were never run. The About dialog and the folder move were not tried on a real data folder.

## 2026-12-13: Inline category and tag create now saves at once

Reason: a category or tag typed in a picker reached the database only on "Add pattern". Other lists did not show it, and it was lost if the form closed.
Decision: `category_picker` and `tag_picker` (`patterns.rs`) save a new name at once and return `true`. The caller then runs `App::reload`. Used in the pattern dialog and in the Unclassified card. The Transactions category filter lists every category, not only those in use.
Limit: a name typed and then abandoned stays. Delete it in the Categories or Tags view.

## 2026-12-13: Tags keep case and special characters

Reason: the founder asked for upper case, lower case and special characters.
Decision: `tags::normalize` only trims and joins spaces. It no longer lowercases and no longer rejects commas. It still rejects an empty tag or one over 40 characters. This supersedes "Tags are lower case, no comma".
Limit: "Work" and "work" are two tags. `;` and `,` in a tag can look like separators in CSV and HTML exports.

## 2026-12-13: Tag ideas removed

Reason: the founder asked for it. `tags::PRESETS`, the "Ideas" row and the "Tag ideas" section are gone.

## 2026-12-13: Edit mode and a category set by hand on one row

Reason: the founder asked to change the category and tags of a row inline in the Transactions table.
Decision: a View/Edit switch. In Edit mode the Category cell is a combobox and the Tags cell is a multi-select. Each change is saved at once, then the data reloads. A category set on a row is stored in the new table `txn_category` (row id to category) and wins over the pattern category in `export::collect`. Clearing it brings the pattern category back. Rename and delete of a category update it.
Rejected: change the pattern instead (a row edit would change many rows). Store the category on `txns` (needs a migration of the main table).
Limits: rule tags are not shown in the Edit cell. A row with a hand category leaves the Unclassified stack. A backup does not carry `txn_category`. The cells were not tried in a live window.

## 2026-12-13: Unclassified rows can be copied

Reason: `TableCell::label` is not selectable. The narration cell in the Unclassified row table is now a selectable label with a "Copy narration" menu. Other columns and the Transactions table are unchanged.

## 2026-12-13: RPM package

Reason: the founder asked for an RPM build.
Decision: `[package.metadata.generate-rpm]` in `crates/bahi-ui/Cargo.toml`, same file list as the `.deb`. Build: `cargo build --release -p bahi-ui && cargo generate-rpm -p crates/bahi-ui -o dist/`.
Limits: no `Requires` lines, not signed, not in the release workflow (the founder said not to touch the workflow yet).

## 2026-12-13: Row edits are one batch in one transaction

Reason: saving many row edits one by one on the UI thread froze the window.
Decision: `store::Edit` (`Category`, `AddTag`, `RemoveTag`) and `Store::apply_edits` run a whole batch inside one SQL transaction: all of it or none. The app runs it on a worker thread (see the Transactions entry below).
Alternative rejected: keep the single calls and only move them to a thread (a failure in the middle leaves half a change).

## 2026-12-13: Yearly and monthly statements of one account overlap safely

Reason: the founder asked if a yearly statement and monthly statements of the same account still give correct rows.
Finding: `Store::import` keeps one row per `(account, date, amount, balance, nth)`. `nth` counts repeats of the same date, amount and balance inside one statement, so overlapping statements give the same key and the second import skips the row. Test `yearly_and_monthly_statements_in_any_order_give_the_same_rows` imports 12 months and the year in three orders, with a debit, refund, debit pattern on one day. Rows are never lost or doubled.
Limits, checked in code but not with real overlapping PDFs: statements must cut at whole days (a statement that ends in the middle of a day can give a different `nth`). The account is found by bank, customer ID and account number, so the digits must be the same in both statements. The narration kept is the one of the first import.

## 2026-12-13: Overview date range

Reason: the founder asked for a date range on the dashboard.
Decision: the range dropdown gains short presets (30 days, this month, 3 and 6 months) and "Pick dates", which shows a FastFrame range picker. The rows, the chart, the table and "Where it went" use `from` to `to`. The month and year projections still read all rows.
Limits: the chosen range is not kept between runs. The picker was not clicked in a live window.

## 2026-12-13: Transactions search filters, with suggestions

Reason: the founder asked for parameters like `-amt:65 -narration:Sendhoor`, with a backslash to escape a leading dash and suggestions while typing.
Decision: `search.rs`. A word that starts with `-` is a filter (`amt`, `narration`, `merchant`, `category`, `tag`, `date`, `type`). `\-text` searches for the text. With no filter in the box the plain search runs as before. Values with spaces go in quotes. `amt` is in rupees, ignores the sign, and takes `65`, `>500`, `100..500`. Each read filter shows as a chip that removes it. Unknown or value-less filters show a note and are left out. Suggestions are buttons; Tab takes the first (the box tells egui it wants Tab).
Limits: Tab and the chips were not tried by hand; only the parser has tests.

## 2026-12-13: Inline edits save in the background after a pause

Reason: the window froze during a save, and a save fired while the person was still editing other cells.
Decision: inline edits are staged and shown at once. They save after 1 s with no edit, no pointer on an edited row and no open menu. The save (open a second connection, `apply_edits`, `Data::load`) runs on a worker thread, one at a time. A failed save restores the stored values and shows the error.
Limits: edits staged in the last second are lost if the window is closed. The single tag add in the old detail pane is gone.

## 2026-12-13: Bulk change needs Apply; pick rows by checkbox or Ctrl-click

Reason: the founder did not want a change to apply the moment a field changed.
Decision: the bulk card is always on screen in Edit mode (same height with no row ticked, so the table does not jump). Fields: category, "use pattern category", add tags, remove tags. Apply sends one batch. Discard clears the fields. The header warns when ticked rows are hidden by a filter; a bulk change still applies to them.
Rejected: auto-apply on each pick (too easy to change many rows by mistake).

## 2026-12-13: Detail pane becomes a View-mode inspector

Reason: the pane repeated what Edit mode does and took 180 px.
Decision: in View mode a card under the table shows date, account, reference, the full narration (selectable) and read-only tags, with Make a rule, Edit tags and close. Edit mode hides it.

## 2026-12-13: Layout fixes found with screenshots

Reason: dev screenshots (`BAHI_SHOT`, now with `BAHI_EDIT=n` and `BAHI_SEARCH=text` hooks) showed View/Edit short of the right edge, a 240 px bulk card and a hidden-row count mismatch.
Decision: egui `Sides` for the filter bar and the edit strip, with a fixed-width box for the View/Edit control (it takes the width it is offered). The bulk fields sit in one row. The totals share the chip row.

## 2026-12-13: A Recurring screen with groups and auto-sort rules

Reason: the founder asked for a list of subscriptions and other repeating payments, in groups, for four rhythms, with rules that sort them.
Decision: `bahi-core/src/recurring.rs` finds one series per merchant from debit rows. A series needs 7 payments (daily), 4 (weekly) or 3 (monthly, quarterly), and most gaps must fit the rhythm. A daily or weekly series must keep its amount within 25%, and the others within 2.5 times. A series is lapsed when the next payment is late by more than 3, 7, 10 or 20 days. Groups, hand picks and rules are in three new tables (`recurring_groups`, `recurring_assign`, `recurring_rules`). A hand pick wins, then the first matching rule, else the series is ungrouped. A rule matches merchant text, a category, a cadence or a minimum amount. "Make rule" turns a hand pick into a merchant rule. The screen is Ctrl+4, so Categories is Ctrl+5 and Accounts is Ctrl+6. `Data::version` lets the screen find the series again only when the data changes.
Rejected: a modal for the rules (the founder works with the table open, so the panel is inline). A stored group on each row (rules would not reach new charges).
Limits: Outlook still has its own "Charges that repeat" list, so the two can differ. Group and rule actions were not tried by hand; the store logic has tests. The phosphor icon names do not match the font that the app loads (for example `CARET_UP` draws a circled arrow), so each icon needs a screenshot check. `ARROW_FAT_UP` and `ARROW_FAT_DOWN` are good.

## 2026-12-13: Recurring finds unlabelled charges, transfers and mixed names

Reason: the founder did not see SIPs, family transfers and unlabelled subscriptions on the Recurring screen.
Decision: a row with no merchant is grouped by `narration_name` (its first three letter-only words, without transfer words, digits or UPI handles). The screen counts every category, so it has no Count transfers box. A series in the "Transfers" category needs only a rhythm, not a steady amount. If one name fails as a whole, `detect` tries each amount band (a step of more than 25% starts a new band) and labels the series "Name (amount)". A Category column shows what is not yet categorized.
Rejected: keeping the Transfers exclusion with a box on the screen (the founder would have to know to tick it).
Limits: a person paid monthly (rent) shows as a recurring charge. Two payments to one name on one day are added together. Only made-up data was checked.

## 2026-12-13: A row stores its category and tags, and rules fill them

Reason: the founder wants one category and many tags on each transaction, rules with conditions, and hand changes that rules do not undo.
Decision: a pattern is a label with regexes and only names the merchant. A rule needs a pattern, can have a condition (amount, type, narration, date), and gives a category and tags. The first rule with a category wins, and all rules add tags. User rules run before built-in rules. A row that the user changed is `edited`, and rules skip it unless the user asks for all rows.
Rejected: the category on the pattern (no conditions possible). The last rule wins (the founder chose the first). A rank number on each rule (order in the list is enough).
Replaces: the model where the category was worked out on each load.

## 2026-12-13: Rules are a tab on the Categories screen

Reason: the founder chose a tab over a new screen.
Decision: tabs Categories, Patterns, Rules and Tags. Unclassified is a view inside Patterns and asks only for a merchant name. "Only mine" hides the built-in patterns and rules.

## 2026-12-13: No migration of older data

Reason: the founder said to forget migrations, to clear all user data, and to add the data again.
Decision: `migrate.rs` and the version 0 and 1 backup readers are deleted. `Store::open` refuses an older database and does not change it. A version 1 backup is refused. The live `bahi.db` was deleted. Two older copies stay in the data folder.
Rejected: a move of the old data to schema version 2 (built and tested, then removed).

## 2026-12-13: Screen tests draw frames without a window

Reason: the click paths and keyboard paths had no check, and input cannot be sent to the real window from a script.
Decision: the body of `App::ui` is `App::draw`. `patterns/ui_tests.rs` runs it in an `egui::Context` at the smallest window size, finds a button by its text, and sends pointer and key events.
Rejected: a new test dependency (`egui_kittest`). The test harness is about 100 lines.

## 2026-12-13: A form button that is not ready is a plain button

Reason: the faded Ember fill made the dark label unreadable.
Decision: `theme::submit_button` gives the primary look only when the form is ready.

## 2026-12-13: A rule takes a list of patterns

Reason: the founder wants more than one pattern on a rule, in one attribute, with no new table.
Decision: `rules.patterns` is a JSON array of pattern ids and replaces `group_id`. A row must match one of the patterns. `Store::open` copies an existing `rules` table to the new form and keeps the rules and tags. A backup writes `patterns` as a list of labels and still reads the old `pattern` key.
Rejected: a `rule_patterns` table (the founder refused a new table). A second column for the other patterns (two places for one list). Labels in the array (a new name would then change every rule).

## 2026-12-13: Combine patterns in an edit mode

Reason: the founder wants to put patterns together.
Decision: "Edit" on the Patterns tab gives each row a tick box. `Store::combine_patterns` joins the regexes under one name, moves the rules to it and removes duplicate rules. The app asks first, because there is no undo.
Rejected: drag and drop (harder to use with a keyboard).

## 2026-12-13: A rule form saves nothing before the rule

Reason: a typed category or tag was stored at once, also when the user closed the dialog.
Decision: the pickers only fill the form. The new pattern, category, tags and rule are saved in one step (`Store::atomic`).

## 2026-12-13: A rule is a flow of boxes

Reason: the founder wants rules like a pipeline, with filters that branch and boxes that add attributes, in the manner of visual scripting. A box can give only tags.
Decision: `rules::Step` is `Add` (category, tags) or `If` (condition, `yes`, `no`). Boxes run top to bottom. The first category that a row gets stays, and all tags add up. The editor is a tree that the app lays out, with a row count on each box. Each rule keeps its own flow and its place in the list. `rules.steps` holds the flow as TOML and replaces `filter`, `category` and `rule_tags`. `Store::open` converts an older table. A backup still reads the old rule keys.
Rejected: a free node canvas and one flow for all rules (the founder chose the tree and one flow for each rule). JSON for the flow (it needs a new dependency).
Replaces: "A rule takes a list of patterns" for the `filter` and `category` columns.

## 2026-12-13: Flows are edited in place

Reason: the founder wants no dialogs on the Rules tab.
Decision: the open flow takes the place of its row. Wires join the boxes. Save flow and Cancel stay in view at the top. The delete confirmation stays a dialog.
Replaces: the rule dialog.

## 2026-12-13: If boxes can test patterns

Reason: the founder wants one flow that gives a category to rent, cook and internet, and a different tag to each.
Decision: `Step::If` has `patterns` and `when`. A row must match one of the patterns (if there are any) and the params. A deleted pattern leaves the box. A box with no pattern left is replaced by its "no" boxes. The Filter box params are stored as one If box around the flow, so there is no new field.

## 2026-12-13: System flows are disabled or restored, not deleted

Reason: the founder wants user flows first, and system flows that can be turned off and put back.
Decision: `rules` has the columns `off`, `changed` and `seed`. An edited system flow stays a system flow, so user flows still run before it. Restore reads `seed_patterns.tsv`.
Rejected: a table of changes (the founder refused a new table).

## 2026-12-13: A rule can have a name

Reason: the founder wants to name rules.
Decision: the column `rules.name` holds an optional name. The lists show it in place of the pattern labels. Restore of a system flow removes its name.
Rejected: the name inside the flow TOML (each flow rewrite would have to keep it).

## 2026-12-13: Patterns are optional on a rule

Reason: the founder wants a rule that has only params in its Filter box.
Decision: a rule needs a pattern, or every top box must be an If box. A rule with no pattern runs on every row. A rule that loses its last pattern is deleted, because it would then take every row.
Rejected: a rule with no condition at all (one wrong save would categorize every row).
Replaces: "a rule needs one or more patterns".

## 2026-12-13: Transactions makes patterns and rules in popups

Reason: the founder does not want to leave Transactions to make a pattern or a rule.
Decision: `patterns::popups` draws the pattern dialog and a rule popup on any screen. The rule popup uses the same editor as the Rules tab. The Rules tab stays inline.

## 2026-12-13: Results show as toasts

Reason: the founder wants to see that a change worked or failed.
Decision: FastFrame `Notifications`, bottom right. The toasts replace the error line at the top of the screen. Inline cell edits show no toast, because they save by themselves.

## 2026-12-13: Every change runs in a job queue

Reason: the founder wants async updates with progress bars.
Decision: `jobs.rs` runs each change on one worker thread, in order. A form closes only when its job works. The bar floats at the bottom and shows after 150 ms, so quick saves do not flash.
Rejected: one thread for each change (two writers at the same time). A bar inside the layout (it would move the screen).

## 2026-12-13: Run rules on Transactions

Reason: the founder wants to run the rules from Edit mode.
Decision: with ticked rows, "Run rules" drops their hand edits and sorts them. It asks for a second press when a ticked row was edited by hand. With no ticked row, it sorts all rows that were not edited by hand.

## 2026-12-13: A job lists its steps

Reason: the founder wants to see what happens, not one label and a bar that repeats.
Decision: the store names each step. The card shows the steps with their results, and a bar only for a step that has a count. It stays 4 s after the job.
Replaces: the bar that showed after 150 ms.

## 2026-12-13: System rules never change an edited row

Reason: the founder wants only their own rules to run on rows they edited.
Decision: an explicit run ("Run rules", "Let rules decide", "Apply rules to all rows") runs only user rules on an edited row. A user rule sets its category and adds its tags. The row stays edited. Automatic runs still skip edited rows.
Rejected: user rules on edited rows at each automatic run (a hand change would be undone at once).
