# Feature Specification: Live Session JIT Expressions, Tuple Deforming, GEQO Selection Bias & Seed Controls (`154`)

**Feature Branch**: `feat/m108-live-session-jit-expressions-tuple-deforming-geqo-selection-bias-and-seed-controls`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending live PostgreSQL session planner tuning in `src/connection/target.rs`, Feature `154` adds four PostgreSQL 14-18 USERSET session controls (`jit_expressions`, `jit_tuple_deforming`, `geqo_selection_bias`, `geqo_seed`) with bounds validation (`on`/`off`, `1.5..=2.0`, `0.0..=1.0`), empty/`default`/`reset` `RESET` semantics, current-value prefill, conditional **Connection details** rows, and disconnect reset.

## User Scenarios and Testing

### User Story 1 - Live Session JIT Sub-Flag & GEQO Tuning (`P1`)

While connected to PostgreSQL, an operator can tune or reset `jit_expressions`, `jit_tuple_deforming`, `geqo_selection_bias`, and `geqo_seed` via `set-jit-expressions`, `set-jit-tuple-deforming`, `set-geqo-selection-bias`, and `set-geqo-seed`, observe active overrides in **Connection details**, and rely on automatic disconnect cleanup without touching server configuration or editor drafts.

## Requirements

- **FR-001**: `src/connection/target.rs` (re-exported via `src/connection/mod.rs`) MUST define bounds constants, `SessionPlannerGuc::{JitExpressions, JitTupleDeforming, GeqoSelectionBias, GeqoSeed}`, and parsers (`parse_geqo_selection_bias_input`, `parse_geqo_seed_input`) with unit tests in `src/connection/target/tests.rs`.
- **FR-002**: `Action::{SetJitExpressions, SetJitTupleDeforming, SetGeqoSelectionBias, SetGeqoSeed}` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four GUCs round-trip and reset against live PostgreSQL 18.7 and reject invalid inputs via `DiagnosticKind::Validation`.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
