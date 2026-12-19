# Tasks: Object Tree Not-Valid Constraints, Disabled Triggers, Seq vs Idx Scans & Column Rare Values SQL (`156`)

## Phase 1: Object SQL Builders & Sidecar Unit Tests

- [x] T001 Implement `build_table_not_valid_constraints_sql`, `build_table_disabled_triggers_sql`, `build_table_seq_vs_idx_scans_sql`, and `build_column_rare_values_sql` in `src/query/object_sql.rs` and unit tests in `src/query/object_sql/tests.rs` (`31 passed`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ObjectTableNotValidConstraints, ObjectTableDisabledTriggers, ObjectTableSeqVsIdxScans, ObjectColumnRareValues}` and `ObjectQuickSqlKind` variants across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`
- [x] T003 Extend discovery (`src/app/discovery/tests.rs`: `36 passed`), keymap (`38 passed`), and reducer (`object_not_valid_constraints_disabled_triggers_seq_vs_idx_scans_and_column_rare_values_work_cleanly`: `1 passed`) tests in `src/app/discovery/tests.rs`, `src/ui/keymap/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `object_not_valid_constraints_disabled_triggers_seq_vs_idx_scans_and_column_rare_values_execute_against_live_postgresql` in `tests/postgres_integration.rs` (`1 passed; 0 failed` on live PG 18.7)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,278` non-doc tests across `55` suites + `0` doc-tests in `1` suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
