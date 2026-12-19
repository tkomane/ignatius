# Tasks: Statement EXPLAIN YAML, No Timing, EXPLAIN XML & NOWAIT (`153`)

## Phase 1: Statement Ops & Sidecar Unit Tests

- [x] T001 Implement `wrap_statement_in_explain_yaml_at`, `wrap_statement_in_explain_no_timing_at`, `wrap_statement_in_explain_xml_at`, and `toggle_statement_nowait_at` in `src/query/statement_ops.rs` (+ unit tests in `src/query/statement_ops/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{WrapStatementInExplainYaml, WrapStatementInExplainNoTiming, WrapStatementInExplainXml, ToggleStatementNowait}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `statement_explain_yaml_no_timing_explain_xml_and_nowait_ops_execute_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
