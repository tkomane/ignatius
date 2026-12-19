# Implementation Plan: Object Tree Controls, Duplicates, Locks, and Index SQL (`098`)

1. Pure core builders & unit tests:
   - `src/app/tree.rs` (+ sidecar `src/app/tree/tests.rs`): `has_expanded_nodes`, `collapse_all`, `clear_filter`.
   - `src/query/object_sql.rs` (+ sidecar `src/query/object_sql/tests.rs`): `build_column_duplicates_sql`, `build_table_locks_sql`, `build_create_index_template_sql`.
2. Live PostgreSQL integration (`tests/postgres_integration.rs`):
   - `object_duplicates_locks_and_create_index_sql_execute_cleanly_against_live_postgresql`.
3. TEA, Keymap, Discovery & Reducer:
   - `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs` (+ `tests.rs`), `src/app/update.rs` (+ `tests.rs`).
4. Docs sync & verification:
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
