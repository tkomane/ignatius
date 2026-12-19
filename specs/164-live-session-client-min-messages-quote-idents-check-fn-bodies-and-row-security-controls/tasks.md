# Tasks: Live Session Client Messages, Quote Identifiers, Check Function Bodies & Row Security Controls (`164`)

## Phase 1: GUC Variants & Target Parsers

- [x] T001 Implement `SessionPlannerGuc::{ClientMinMessages, QuoteAllIdentifiers, CheckFunctionBodies, RowSecurity}` and `parse_client_min_messages_input` in `src/connection/target.rs` and `src/connection/mod.rs` (+ unit tests in `src/connection/target/tests.rs`: `50 passed`)

## Phase 2: TEA Actions, Keymap, Discovery, Layout & Reducer

- [x] T002 Wire `Action::{SetClientMinMessages, SetQuoteAllIdentifiers, SetCheckFunctionBodies, SetRowSecurity}` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`: `36 passed`), keymap (`38 passed`), layout (`src/ui/layout/tests.rs`: `150 passed`), and reducer (`src/app/update/tests.rs`: `1 passed`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `session_client_min_messages_quote_idents_check_fn_bodies_and_row_security_controls_work_against_live_postgresql` in `tests/postgres_integration.rs` and verify against live PostgreSQL 18.7 (`1 passed; 0 failed`)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all -- --check`, focused suites, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,303` non-doc tests across `55` suites + `0` doc-tests in `1` suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
