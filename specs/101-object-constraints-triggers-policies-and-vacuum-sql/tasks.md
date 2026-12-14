# Tasks: Object Constraints, Triggers, Policies, and Vacuum SQL (`101`)

**Input**: `specs/101-object-constraints-triggers-policies-and-vacuum-sql/{spec.md,plan.md}`

## Phase 1: Pure Builders & Live PG Verification

- [x] T001 Add `is_table_relation`, `is_trigger_relation`, `build_table_constraints_sql`, `build_table_triggers_sql`, `build_table_policies_sql`, and `build_vacuum_template_sql` in `src/query/object_sql.rs` and `src/query/object_sql/tests.rs`
- [x] T002 Add `object_constraints_triggers_policies_and_vacuum_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ObjectTableConstraints, ObjectTableTriggers, ObjectTablePolicies, ObjectVacuumTemplate}` and `ObjectQuickSqlKind::{TableConstraints, TableTriggers, TablePolicies, VacuumTemplate}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
