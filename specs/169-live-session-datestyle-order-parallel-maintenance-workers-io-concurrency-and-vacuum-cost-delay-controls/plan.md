# Implementation Plan: Live Session Date Style Order, Parallel Maintenance Workers, IO Concurrency & Vacuum Cost Delay (`169`)

1. Refuse every session control outside a confirmed autocommit state: one guard in `src/app/update.rs`, one availability arm in `src/app/discovery.rs`, with reducer, discovery and live rollback tests. Commit on its own.
2. Add the four `SessionPlannerGuc` variants and parsers in `src/connection/target.rs`, re-export in `src/connection/mod.rs`, and test in `src/connection/target/tests.rs`.
3. Wire actions, prompt hints, **Connection details** rows, prefill and disconnect reset across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs` and `src/app/update.rs`, with their sidecar tests.
4. Add the live PostgreSQL test and sync governed docs.
