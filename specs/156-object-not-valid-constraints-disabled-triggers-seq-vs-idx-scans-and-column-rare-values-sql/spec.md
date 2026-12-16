# Feature Specification: Object Tree Not-Valid Constraints, Disabled Triggers, Seq vs Idx Scans & Column Rare Values SQL (`156`)

**Feature Branch**: `feat/m110-object-not-valid-constraints-disabled-triggers-seq-vs-idx-scans-and-column-rare-values-sql`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending Object Tree quick SQL generation in `src/query/object_sql.rs`, Feature `156` adds four non-executing PostgreSQL 14-18 audit builders for the Object Tree: `NOT VALID` table constraint audit (`object-table-not-valid-constraints`), disabled/replica/always trigger audit (`object-table-disabled-triggers`), sequential vs index scan ratio audit (`object-table-seq-vs-idx-scans`), and least-frequent column values audit (`object-column-rare-values`).

## User Scenarios and Testing

### User Story 1 - Non-Executing Constraint, Trigger, Scan Ratio & Rare-Value Audits (`P1`)

When focused on an eligible relation or column in the Object Tree, invoking any of `object-table-not-valid-constraints`, `object-table-disabled-triggers`, `object-table-seq-vs-idx-scans`, or `object-column-rare-values` validates identifiers, builds an injection-safe `search_path`-qualified SQL draft within the byte cap, inserts it into the SQL editor as one atomic undo step, transfers focus to Editor, and never executes SQL automatically.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_not_valid_constraints_sql`, `build_table_disabled_triggers_sql`, `build_table_seq_vs_idx_scans_sql`, and `build_column_rare_values_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableNotValidConstraints, ObjectTableDisabledTriggers, ObjectTableSeqVsIdxScans, ObjectColumnRareValues}` and `ObjectQuickSqlKind::{TableNotValidConstraints, TableDisabledTriggers, TableSeqVsIdxScans, ColumnRareValues}` MUST wire across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL queries cleanly against live PostgreSQL 14-18 (`JobId(10127)..=JobId(10130)`).
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
