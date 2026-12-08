# Tasks: Result Copy Markdown/CSV and Row Insert SQL (`079`)

**Input**: `specs/079-result-copy-markdown-csv-and-row-insert/{spec.md,plan.md}`

## Phase 1: Pure Core Result Copy & Insert Builders

- [x] T001 Add `MAX_MARKDOWN_COPY_ROWS`, `build_row_insert`, `build_row_csv`, and `build_markdown_table` to `src/query/copy_sql.rs`
- [x] T002 Add comprehensive unit tests in `src/query/copy_sql/tests.rs` (quoting, NULL vs empty string, NUL refusal, 1 MiB cap, RFC 4180 CSV, GFM Markdown escaping, 200-row cap)

## Phase 2: App Model, Value-Free Review, Keymap, Discovery & Reducer

- [x] T003 Add `CopyKind::{RowCsv, RowMarkdown, TableMarkdown}` in `src/app/model.rs` and value-free confirmation prompts in `src/ui/review.rs`
- [x] T004 Add `Action::{InsertRowSql, CopyRowAsCsv, CopyRowAsMarkdown, CopyTableAsMarkdown}` in `src/app/message.rs` and `CONFIGURABLE` entries in `src/ui/keymap.rs`
- [x] T005 Wire all 4 actions in `src/app/discovery.rs` (`palette_actions`, `"Results"` group, availability, prerequisites) and `src/app/update.rs` (`insert_row_sql`, `begin_copy_retained`, `copy_payload_for_candidate`, Command Palette entries)

## Phase 3: Reducer, Discovery & Review Tests

- [x] T006 Add reducer tests in `src/app/update/tests.rs` for `InsertRowSql`, `CopyRowAsCsv`, `CopyRowAsMarkdown`, `CopyTableAsMarkdown`, OSC 52 opt-in, staleness, and truncation
- [x] T007 Add discovery tests in `src/app/discovery/tests.rs` and value-free review tests in `src/ui/review/tests.rs`

## Phase 4: Documentation Sync & Verification

- [x] T008 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md` (zero em/en dashes)
- [x] T009 Run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
