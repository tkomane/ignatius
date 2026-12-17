# Tasks: Live Session Date Style Order, Parallel Maintenance Workers, IO Concurrency & Vacuum Cost Delay (`169`)

## Phase 1: Session settings are refused inside a transaction

- [x] T001 Require autocommit in the session setting guard and discovery, re-check it on the read-only disable review, and add reducer and discovery tests
- [x] T002 Add `session_setting_made_inside_a_transaction_is_reverted_by_rollback_on_live_postgresql` and verify against live PostgreSQL 18.7
- [x] T003 Correct earlier session-control specs, `docs/design/keymap.md`, `docs/support/compatibility.md` and `CHANGELOG.md`

## Phase 2: GUC variants and parsers

- [x] T004 Implement the four variants and parsers with unit tests

## Phase 3: Actions, keymap, discovery, layout and reducer

- [x] T005 Wire the four actions end to end
- [x] T006 Add discovery, keymap, layout and reducer tests

## Phase 4: Live integration and docs

- [x] T007 Add the live PostgreSQL round-trip test and verify against 18.7
- [x] T008 Sync governed docs and record `docs/status.md`
- [x] T009 Run `xtask verify` (`3,369` passed) and `xtask security` (`7/8`, `cargo-deny` skipped); hosted CI on PostgreSQL 14-18 gates the merge
