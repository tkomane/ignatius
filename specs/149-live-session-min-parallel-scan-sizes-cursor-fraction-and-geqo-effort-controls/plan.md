# Implementation Plan: M103 Live Session Min Parallel Scan Sizes, Cursor Tuple Fraction & GEQO Effort Controls (`149`)

1. Add `MIN_PARALLEL_TABLE_SCAN_SIZE_KB..=MAX_PARALLEL_TABLE_SCAN_SIZE_KB` (`8kB..=64GB` or `0`), `MIN_PARALLEL_INDEX_SCAN_SIZE_KB..=MAX_PARALLEL_INDEX_SCAN_SIZE_KB` (`8kB..=64GB` or `0`), `MIN_CURSOR_TUPLE_FRACTION..=MAX_CURSOR_TUPLE_FRACTION` (`0.0..=1.0`, `-0.0` normalized to `"0"`), and `MIN_GEQO_EFFORT..=MAX_GEQO_EFFORT` (`1..=10`), shared `parse_pg_zero_or_memory_guc_input`, `SessionPlannerGuc` variants, and parsers in `src/connection/target.rs` (re-exported from `src/connection/mod.rs`).
2. Add sidecar unit tests in `src/connection/target/tests.rs`.
3. Wire `Action` variants, `Model` state fields, `NamePrompt` hints, `ui/keymap.rs` entries, `discovery.rs` availability/prerequisites, `update.rs` handlers/prefill/reset, and `ui/widgets/palette.rs` **Connection details** rows with discovery, keymap, layout, and reducer tests.
4. Add `session_min_parallel_scan_sizes_cursor_fraction_and_geqo_effort_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`.
5. Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes), run full verification + security gates, and open/merge the PR.
