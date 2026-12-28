# Plans, copies and lists that said something else than was there - 28 December 2026

- **Partition plans** (`src/partition/mod.rs`): a bound with a UTC offset was read without it, so with a time zone other than UTC a plan could expire a partition too early or refuse a free interval. Partitions of a partition counted as partitions of the table itself, so a plan could detach and drop one by the date of another key. `PartitionEntry::level` now tells them apart.
- **Overloaded functions** (`every_overload` in `src/postgres/metadata.rs`): the object tree knows a function by its name alone, and the definition was that of the oldest overload. All of them are shown now, as SQL that still runs.
- **HTML and XML copies** (`escape_markup` in `src/query/copy_sql.rs`): line breaks and tabs became the letters `\n` and `\t`.
- **Result comparison** (`bounded_copy` in `src/result_diff/mod.rs`): only the pinned side was cut at 64 KiB and 512 columns, so what was cut looked changed. Both sides are cut alike, and a cut cell carries a digest of all of it.
- **Runbooks**: cells after the 200th were left out with exit `0`. Such a file is now refused before anything runs. A file over 1 MiB was refused before.
- **Synthetic data and sync order** (`src/seed/mod.rs`, `src/sync/mod.rs`): a foreign key got primary-key values whatever column it references, and a table below a foreign-key cycle could come before its parent.
- **Keys with Shift** (`fires` in `src/ui/keymap.rs`): a terminal sends a capital letter for Shift with a letter, and a code of its own for `Shift+Tab`. The configuration accepted such keys and they never matched.
- **Lists that did not scroll** (`first_row_shown` in `src/ui/widgets/overlays.rs`): the import wizard's mapping, data masking, data sync, synthetic seed and both lists of the connection pool screen. In the first two a key changes the selected row.
- **Connection details**: longer than 80x24 and not scrollable, so the TLS and authentication facts were missing without a sign. The rows are counted and scrolled as in the `Ctrl+K` guide.
- **Array slices**: `a[1:n]` asked for a value of `:n`. After a number, `)` or `]` inside brackets the colon now belongs to the slice.
- **`cargo xtask install`** took `target/release/ignatius` whatever Cargo had built. It now takes the path that Cargo reports.
- **Reproduced first** on `7c0c863b`, the plans, the seed, the slice and the definition on PostgreSQL 14, the rest in tests. Each new test fails with its fix taken out.
- **Still open**:
  - `a[low:high]` with words on both sides still asks for `:high`, because it looks like a parameter after a word. The documentation says what to write.
  - `pool-stats` cannot read the admin console of PgBouncer. The documentation now says so. PgBouncer itself was not available for a trial.
  - `RoutineExecutionOptions::timeout_ms` is set and never used. No text promises that limit, and the documentation describes the ones that apply.
- **Verification**: library tests, and the focused integration tests on PostgreSQL 14. Full suite and QA: recorded in the pull request.
