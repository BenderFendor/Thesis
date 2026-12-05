# Vendored crates

Third-party crates the backend patches. Each entry names the upstream version,
the change, and why. Upgrading the upstream crate means copying the new release
here and reapplying the patch.

## sqlx-sqlite 0.8.6

Source: crates.io `sqlx-sqlite` 0.8.6 (MIT OR Apache-2.0), unmodified except
`src/types/chrono.rs`.

Change: the `DateTime<Tz>` and `NaiveDateTime` encoders write one form,
`YYYY-MM-DD HH:MM:SS.ffffff`, with exactly six fraction digits (microseconds,
PostgreSQL's precision). A `DateTime<Tz>` is converted to UTC first and written
without an offset. Upstream writes a `DateTime` as RFC 3339 in its own offset and
both types with 0 to 9 fraction digits. Decoding is unchanged: upstream already
reads this form as UTC for `DateTime<Utc>`.

Why: SQLite stores timestamps as text and compares them as text.

- Upstream writes the same instant as `08:00:00`, `08:00:00.123` or
  `08:00:00.123000` depending on its nanoseconds, so a value read back and bound
  again does not compare equal to the stored text, and cursor pagination repeats
  rows.
- A `DateTime<Utc>` bound against a column of `NaiveDateTime` values compared
  `2026-10-21T21:04` with `2026-10-21 21:04`, where the space sorts first; the
  news cursor skipped articles that way.
- Fewer than six digits merges instants PostgreSQL kept apart: 64 of 16,638
  imported articles differ only in microseconds, and their order changed.

With one form for every timestamp column, text order is time order whichever
type is bound. SQL writes the same width with `strftime('%Y-%m-%d %H:%M:%f000',
'now')` (SQLite's clock has milliseconds). The schema's CHECK constraints refuse
any other form, and `tools/sql-check.py` flags a clock without the `000` pad.

The patch is enabled by `[patch.crates-io]` in `backend/Cargo.toml` (and in
any other workspace that builds `thesis-db`).
