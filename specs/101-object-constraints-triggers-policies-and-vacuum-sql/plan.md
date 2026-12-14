# Implementation Plan: Object Constraints, Triggers, Policies, and Vacuum SQL (`101`)

1. Pure builders & unit tests (`src/query/object_sql.rs`, `src/query/object_sql/tests.rs`):
   - Add `is_table_relation` and `is_trigger_relation`.
   - Add `build_table_constraints_sql`, `build_table_triggers_sql`, `build_table_policies_sql`, and `build_vacuum_template_sql`.
2. TEA, Keymap, Discovery & Reducer (`src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`, plus sidecar `tests.rs`):
   - Wire `Action::{ObjectTableConstraints, ObjectTableTriggers, ObjectTablePolicies, ObjectVacuumTemplate}` and `ObjectQuickSqlKind::{TableConstraints, TableTriggers, TablePolicies, VacuumTemplate}`.
3. Live PG verification, docs sync & gates:
   - Add `object_constraints_triggers_policies_and_vacuum_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
