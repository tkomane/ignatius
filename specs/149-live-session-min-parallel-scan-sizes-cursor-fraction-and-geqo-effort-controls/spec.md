# Feature Specification: Live Session Min Parallel Scan Sizes, Cursor Tuple Fraction & GEQO Effort Controls (`149`)

**Feature Branch**: `feat/m103-live-session-min-parallel-scan-sizes-cursor-fraction-and-geqo-effort-controls`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Building on `SessionPlannerGuc` in `src/connection/target.rs`, Feature `149` adds four PostgreSQL 14-18 `USERSET` session planner controls to the command palette and **Connection details** overlay: `min_parallel_table_scan_size` (`set-min-parallel-table-scan-size`, `0` or `8kB..=64GB`), `min_parallel_index_scan_size` (`set-min-parallel-index-scan-size`, `0` or `8kB..=64GB`), `cursor_tuple_fraction` (`set-cursor-tuple-fraction`, `0.0..=1.0`), and `geqo_effort` (`set-geqo-effort`, `1..=10`). Empty, `default`, or `reset` input issues `RESET <guc>` cleanly.

## User Scenarios and Testing

### User Story 1 - Bounded Session Planner Tuning & Reset (`P1`)

While connected to PostgreSQL with runtime idle and in autocommit (Feature 169: refused while a transaction is open), an operator invokes `set-min-parallel-table-scan-size`, `set-min-parallel-index-scan-size`, `set-cursor-tuple-fraction`, or `set-geqo-effort` from the command palette, sees any currently tracked session value prefilled, applies a validated value or `RESET`, sees the server-confirmed value in **Connection details**, and has all tracked values cleared automatically on disconnect.

## Requirements

- **FR-001**: `src/connection/target.rs` and `src/connection/mod.rs` MUST export `SessionPlannerGuc::{MinParallelTableScanSize, MinParallelIndexScanSize, CursorTupleFraction, GeqoEffort}`, range constants, and `parse_min_parallel_table_scan_size_input`, `parse_min_parallel_index_scan_size_input`, `parse_cursor_tuple_fraction_input`, and `parse_geqo_effort_input` (`src/connection/target/tests.rs`).
- **FR-002**: `Action::{SetMinParallelTableScanSize, SetMinParallelIndexScanSize, SetCursorTupleFraction, SetGeqoEffort}` MUST wire through `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL round-trips (`SET`, `SHOW`, `RESET`) and `DiagnosticKind::Usage` refusal of invalid values.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
