# Tasks: Interactive Transaction Controls and Savepoints

- [x] T001 Create pure `src/query/tx.rs` and sidecar `src/query/tx/tests.rs`, exported from `src/query/mod.rs`.
- [x] T002 Implement `Session::execute_transaction_control` in `src/postgres/session.rs` returning truthful `TransactionState` and optional `Diagnostic`.
- [x] T003 Wire `Action`, `Effect`, `Message`, `NamePurpose`, `Model`, reducer transitions, savepoint stack lifecycle, PROD commit confirmation, and discovery entries in `src/app/`.
- [x] T004 Wire `CONFIGURABLE`, `NamePrompt`, `Kind::Production` commit title, and header savepoint count in `src/ui/`, and runtime execution in `src/cli/interactive.rs`.
- [x] T005 Add reducer, discovery, and 40x8 UI tests (`src/app/update/tests.rs`, `src/app/discovery/tests.rs`, `src/ui/widgets/tests.rs`) and live PostgreSQL integration test (`tests/postgres_integration.rs`).
- [x] T006 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md`, and run `xtask verify`, `xtask security`, and hosted CI.
