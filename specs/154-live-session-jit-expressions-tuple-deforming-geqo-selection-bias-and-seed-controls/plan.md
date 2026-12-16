# Implementation Plan: Live Session JIT Expressions, Tuple Deforming, GEQO Selection Bias & Seed Controls (`154`)

1. Add `MIN_GEQO_SELECTION_BIAS`, `MAX_GEQO_SELECTION_BIAS`, `MIN_GEQO_SEED`, `MAX_GEQO_SEED`, `SessionPlannerGuc::{JitExpressions, JitTupleDeforming, GeqoSelectionBias, GeqoSeed}`, and parsers in `src/connection/target.rs`, re-export in `src/connection/mod.rs`, and test in `src/connection/target/tests.rs`.
2. Wire TEA actions, prompt hints, **Connection details** rows, prefill, and disconnect reset across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/discovery/tests.rs`, `src/ui/widgets/palette.rs`, `src/ui/layout/tests.rs`, `src/app/update.rs`, and `src/app/update/tests.rs`.
3. Add live PG 18.7 integration test in `tests/postgres_integration.rs`, update governed docs with zero em/en dashes, run `xtask verify` and `xtask security`, push branch, open PR, wait for green CI/CodeQL, and squash-merge into `main`.
