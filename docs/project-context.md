# Bahi context

## Purpose and status

Bahi is a FalseAvarn desktop app that tracks personal expenses. It reads bank statements and stores them on the user's computer. Source: founder request, 2026-12-11.

Status (2026-12-11): working app, version 0.0.0. Statements from HDFC, Axis and IDFC First import. Patterns, tags, reports, export and backup work. The name and color are confirmed. See `context.md` for the full list and where to resume.

## Name and color

* Name: **Bahi**, from "bahi-khata", the traditional Indian account book. The founder chose it on 2026-12-11.
* Identity color: **Ember** `#F4623A`, token `ember`. It is a new palette extension. The founder confirmed it on 2026-12-11. The registry and site catalog are not updated yet.
* Contrast with Obsidian `#111315` is about 5.7:1. Other hues: Dawn amber 38 degrees, Radish 340 degrees, Ember about 12 degrees.
* Debit and credit need their own semantic colors. Do not use Ember for debits. Do not use color alone to show debit or credit.

## Confirmed requirements (2026-12-11)

* Rust desktop app. UI toolkit: `eframe`/`egui` (decided 2026-12-11).
* Open source, MIT license (chosen 2026-12-11).
* Import bank statements as PDF or TXT. A statement covers one month or one year.
* Read the customer ID from the statement. Use it as the primary key of a bank account.
* Maintain banks and accounts.
* Match expenses to merchants with regex patterns (for example Swiggy). Seed the patterns from common Indian UPI, card and bank narrations.
* Store credits and debits.
* Show breakdowns by day, week, month and year. Add projections.
* Some PDFs need a password. The app must ask for it and open the file.

## Data boundaries

Built:
* Bahi owns statements, accounts, transactions, patterns, categories, tags, tag rules and tag colors.
* Bahi stores data on the user's computer. It sends nothing to FalseAvarn.
* Amounts are integer paise. Currency is INR first.
* No other app consumes Bahi data. The Budget tracker may read spending totals later. No contract exists.

## Design context

Bahi has a UI. The FalseAvarn design system applies. Bahi uses `egui`, as Folio does. Map each token to an `egui` style value.

## Open decisions

* Statement parsers and sample files must not contain real personal data.
* More banks. Three exist (HDFC, Axis, IDFC First). Each new bank needs one parser that reconciles.
* Whether to encrypt the database (it is not encrypted now). The statement password must never be stored. A backup file has full account numbers and is not encrypted.
* Privacy Policy section for Bahi on falseavarn.com. It must exist before release.

## Sample statements

Source: founder, 2026-12-11. Real statements are in `repo/`. Git ignores them (`.gitignore`). Never commit them. Never copy their content into docs or tests. Use made-up data for tests.

Three banks, three layouts. Checked with `pdftotext -layout`:

| Bank | Password | Account key label | Date format | Amount format | Notes |
| --- | --- | --- | --- | --- | --- |
| Axis | none | `Customer ID:` (top right) | `01-01-2026` | `15000.00` | Narration wraps over two lines. Debit and Credit are separate columns. |
| HDFC | yes | `Cust ID :` (top right) | `01/01/26` | `213,085.82` | Narration wraps over several lines. Withdrawal and Deposit are separate columns. The password equals the customer ID. |
| IDFC First | none | `CUSTOMER ID :` (top left) | `2026-01-01` | `3,41,051.32` (lakh grouping) | Opening and closing totals in a header row. Useful as a check. |

Consequences:
* One parser per bank. A shared interface returns date, narration, debit, credit, balance.
* Check each parse: opening balance plus credits minus debits must equal the closing balance.
* A debit or credit is not always clear from the column. Use the balance change to confirm.
* For a password-protected file, try the customer ID first only if the user typed it. Never store the password.
* HDFC text is large (about 500 KB for the year). Parse by streaming.

## Layers

* `bahi-core`: model, parsers, patterns, storage, reports. No UI code.
* `bahi-ui`: `egui` screens. It calls core and holds no business logic.
* UI work needs these skills first: `impeccable`, `frontend-design:frontend-design`, `ui-ux-pro-max`.
