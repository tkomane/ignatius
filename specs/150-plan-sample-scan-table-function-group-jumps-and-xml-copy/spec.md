# Feature Specification: Query Plan Sample Scan, Table Function Scan & Group Jumps + XML Copy (`150`)

**Feature Branch**: `feat/m104-plan-sample-scan-table-function-group-jumps-and-xml-copy`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending `PlanDocument`, `PlanView`, and bounded plan export formats in `src/query/plan.rs` and `src/app/plan.rs`, Feature `150` adds three local depth-first node jump actions (`plan-jump-sample-scan` for `Sample Scan` nodes, `plan-jump-table-function` for `Table Function Scan` nodes, and `plan-jump-group` for `Group` nodes) along with sanitized, entity-escaped, bounded XML document export (`copy-plan-xml`, `PlanDocument::render_xml`, `CopyKind::PlanXml`) via opt-in OSC 52 clipboard confirmation.

## User Scenarios and Testing

### User Story 1 - Node Jumps & XML Plan Export (`P1`)

When viewing a retained PostgreSQL `EXPLAIN` or `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` plan, an operator can jump depth-first across `Sample Scan` (displaying `Sampling Method`), `Table Function Scan` (displaying `Table Function Name`), or `Group` nodes without touching the database, and can export the retained plan hierarchy as a `<plan><nodes><node .../></nodes></plan>` XML document up to `MAX_PLAN_JSON_BYTES` after explicit confirmation.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST retain `Sampling Method` and `Table Function Name` in `DISPLAY_FACTS`, implement `PlanNode::{is_sample_scan_node, is_table_function_scan, is_group_node}`, `PlanDocument::{sample_scan_paths, table_function_scan_paths, group_node_paths, render_xml}`, `node_flags`, and Markdown/JSON summary counts (`sample_scans`, `table_functions`, `group_nodes`), and `src/app/plan.rs` MUST implement `PlanView::{jump_to_next_sample_scan, jump_to_next_table_function, jump_to_next_group}`.
- **FR-002**: `Action::{PlanJumpSampleScan, PlanJumpTableFunction, PlanJumpGroup, CopyPlanXml}` and `CopyKind::PlanXml` MUST wire through `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with unit tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all three live plan node types and `render_xml()` against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
