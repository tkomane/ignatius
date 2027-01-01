# `browse --after` preserves commas in text keys - 1 January 2027

Fixes the known fault listed in `docs/support/compatibility.md` where `ignatius browse --after` refused a text key containing a comma.

- **Cause**: `BrowseArgs.after` used clap's `value_delimiter = ','`, splitting every `--after` argument on commas before the table's primary-key column count or inheritance reach was known. A single-column text key such as `a,b` was split into two values and rejected with exit `2`.
- **Fix**: removed `value_delimiter = ','` from `BrowseArgs.after` in `src/cli/mod.rs` and moved splitting into `browse_cursor(pk_columns, key_reach, after)`:
  - When `--after` is repeated (`after.len() > 1`), each flag is kept verbatim as one cursor value (including commas inside composite-key values and `(block,item)` ctids).
  - When a single `--after` is passed for a single-column key on a non-addressed table, commas stay inside the value.
  - On an addressed inheritance parent (`KeyReach::Shared { addressed: true, .. }`), a valid trailing `,tableoid,(block,item)` suffix is split from a single `--after` while preserving commas inside a single-column key.
  - For composite keys passed in one `--after`, values continue to be split on commas; mismatched counts and keyless tables still exit `2`.
- **Docs**: updated `BrowseArgs.after` help text, `docs/reference/cli.md`, and `docs/support/compatibility.md` (marking the 0.1.0-rc.5 fault as fixed after 0.1.0-rc.5).
- **Verified**:
  - `cargo fmt --check`: pass.
  - Unit tests (`cli::tests::browse*`, `crud::tests`): 3/3 and 26/26 passed.
  - Live PostgreSQL 18.7 on macOS arm64 (`IGNATIUS_DEV_PORT=55482`):
    - `crud_contract`: 2/2 passed (including `browse_command_paginates_text_keys_containing_commas`).
    - `complete_answers_contract browse`: 2 passed, 1 skipped (pre-PG18 nullable child PK).
    - `qa_shared_keys_and_drops_contract`: 6 passed, 3 skipped (pre-PG18 nullable child PK).
- **Not verified**: full `cargo xtask verify` suite, PostgreSQL 14-17 (including pre-18 nullable child PK tests), Linux, and Windows.
