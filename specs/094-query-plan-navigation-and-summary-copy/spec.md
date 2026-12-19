# Feature Specification: Query Plan Hotspot/Mismatch Navigation and Summary Copy (`094`)

**Feature Branch**: `feat/m48-query-plan-navigation-and-summary-copy`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When reading deep or wide PostgreSQL `EXPLAIN` / `EXPLAIN ANALYZE` plan trees in Ignatius, operators need single-command navigation directly to the bottleneck node (`plan-jump-hotspot`) or across row-estimate mismatches >= 10x (`plan-jump-mismatch`), quick tree expansion/collapse (`plan-expand-all`, `plan-collapse-all`), and an opt-in value-free OSC 52 copy of the sanitized plan summary (`copy-plan-summary`). All five actions operate purely on the active ready `PlanDocument` without re-executing SQL or contacting PostgreSQL.

## User Scenarios and Testing

### User Story 1 - Jump to Hotspot & Cycle Row-Estimate Mismatches (Priority: P1)

When a ready `PlanDocument` is visible in Results, `plan-jump-hotspot` focuses Results, jumps directly to `document.attention_path`, and expands any collapsed ancestor nodes along the path. `plan-jump-mismatch` steps forward in depth-first tree order (wrapping around) to the next node satisfying `estimate_mismatch()`, auto-expanding ancestors along the way, or reports clearly when no mismatch exists. `plan-expand-all` expands all collapsed branches and `plan-collapse-all` collapses nested branches while keeping selection visible.

### User Story 2 - Copy Bounded Plan Summary via Opt-In OSC 52 Review (Priority: P1)

With a ready `PlanDocument` and `[clipboard] osc52 = true`, `copy-plan-summary` renders a deterministic, control-char-sanitized text outline of the plan bounded to `MAX_PLAN_JSON_BYTES = 1 MiB` (showing node types, relations, indexes, costs, actual timings, self time, `[hotspot]`, and `[estimate mismatch]`) and stages an opt-in value-free confirmation review before writing OSC 52.

## Requirements

- **FR-001**: `src/query/plan.rs` (+ sidecar `src/query/plan/tests.rs`) MUST add `PlanDocument::estimate_mismatch_paths` and `PlanDocument::render_summary` bounded to `MAX_PLAN_JSON_BYTES = 1 MiB` and sanitizing server strings.
- **FR-002**: `src/app/plan.rs` (+ sidecar `src/app/plan/tests.rs`) MUST add `PlanView::{jump_to_hotspot, jump_to_next_mismatch, expand_all, collapse_all}`.
- **FR-003**: `CopyKind::PlanSummary`, `Action::{PlanJumpHotspot, PlanJumpEstimateMismatch, PlanExpandAll, PlanCollapseAll, CopyPlanSummary}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with zero SQL execution.
- **FR-004**: Governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
