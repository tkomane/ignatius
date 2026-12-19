# Tasks: Statement DISTINCT/RETURNING Toggles, JSONB Aggregation Wrap, and PL/pgSQL DO Block Wrap (`108`)

**Input**: `specs/108-statement-distinct-returning-json-agg-and-do-block/{spec.md,plan.md}`

## Phase 1: Pure Statement Transforms & Unit Tests

- [x] T001 Extend `StatementOpError`/`WrapKind` and implement `toggle_statement_distinct_at`, `toggle_statement_returning_at`, `wrap_statement_in_json_agg_at`, and `wrap_statement_in_do_block_at` in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ToggleStatementDistinct, ToggleStatementReturning, WrapStatementInJsonAgg, WrapStatementInDoBlock}` and `StatementTransformKind` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `statement_distinct_returning_json_agg_and_do_block_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
