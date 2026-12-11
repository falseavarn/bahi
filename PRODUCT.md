# Product

<!-- impeccable:product-schema 1 -->

## Platform

desktop (native Rust app drawn with egui; none of web, ios or android)

## Stack

Rust 2024, `eframe`/`egui`. Two crates: `bahi-core` (no UI code) and `bahi-ui`. Decided by the founder on 2026-12-11.

## Users

A power user who downloads bank statements as PDF or TXT and wants to see where money goes. They are at ease with dense tables, regex patterns and keyboard shortcuts. First user: the founder. Open-source release planned. (Confirmed 2026-12-11.)

## Product Purpose

Bahi reads bank statements, stores them on the user's own computer, and shows credits, debits, breakdowns by day, week, month, year and financial year, and projections. Success: a user imports a year of statements from several banks and trusts the totals, because every import reconciles to the bank's closing balance.

## Positioning

Local-first and open source. Statements never leave the computer. Every row is checked against the bank's own balances, so numbers can be trusted. Patterns are plain regex that the user can read and edit.

## Operating Context

Statements come as PDF (sometimes password protected) or TXT from HDFC, Axis and IDFC First so far. The customer ID printed on a statement keys the bank account. Amounts are INR in paise. Financial year runs April to March. Real statements are private and must never appear in the repository, docs or tests.

## Capabilities and Constraints

Built in `bahi-core`: PDF reader with password, parsers for three banks, bank detection, SQLite store with overlap-safe import, merchant patterns (built-in plus user rules), reports (breakdowns, category and merchant totals, month pace, trailing average, financial-year projection, balance projection with runway, recurring charges).
Constraints: UI holds no business logic. Category is computed from patterns, not stored on a row. "Transfers" are excluded from spending by default. Database is not encrypted yet.
First UI screens (confirmed 2026-12-11): import and accounts, overview dashboard, transactions and patterns, recurring and runway.

## Brand Commitments

Name: Bahi (from "bahi-khata", the traditional account book). Identity color: Ember `#F4623A`, token `ember`. Part of the FalseAvarn family: the shared design language (Obsidian `#111315`, Canvas `#FAFAF9`, Avzinc `#71717A`; Space Grotesk, Inter, JetBrains Mono) applies. Terms, Privacy and Support link to falseavarn.com.

## Evidence on Hand

Three real statements in `repo/` (git-ignored, private). No screenshots, no logo yet. No testimonials or user data. Do not invent any.

## Product Principles

1. Trust the number: show reconciliation status wherever a total appears.
2. Dense and scannable beats spacious. The user is a power user.
3. Local and visible: say where data lives and never imply a network.
4. Money is read, not decorated: debit and credit never rely on color alone.
5. User rules always beat built-in rules and are easy to inspect.

## Accessibility & Inclusion

Readable contrast on dark surfaces, keyboard operation for every action, text labels with color. Hindi or other scripts in narrations must display correctly.
