# Feature Specification: Object Tree Sample, Column Index, Visibility Map and Time Bucket SQL (`171`)

**Feature Branch**: `feat/m125-object-select-sample-column-indexes-visibility-map-and-time-buckets`
**Created**: 2026-12-17
**Status**: Implemented, full verify and hosted CI pending

## Overview

Four PostgreSQL 14-18 Object Tree quick-SQL builders. Each inserts one undoable editor draft and executes nothing: `object-select-sample`, `object-column-indexes`, `object-table-visibility-map` and `object-column-time-buckets`.

## User Scenarios and Testing

### User Story 1 - Draft an audit from the selected relation or column (`P1`)

With Objects focused, an operator drafts a block sample of a table, an audit of the indexes that use a column, the visibility map estimate of a table, or rows-per-day buckets of a date or timestamp column.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST build the four statements with quoted identifiers, escaped literals and the 1 MiB cap.
- **FR-002**: `Action::{ObjectSelectSample, ObjectColumnIndexes, ObjectTableVisibilityMap, ObjectColumnTimeBuckets}` MUST be wired through the keymap, discovery and reducer, with no default chord.
- **FR-003**: `object-table-visibility-map` MUST be refused for a partitioned table. It has no pages of its own, and `relpages` reads -1 after `ANALYZE`, which would report 0.00 percent all-visible.
- **FR-004**: `object-column-time-buckets` MUST accept only built-in `date` and `timestamp` types; arrays, domains and user types whose name starts with `timestamp` are refused.
- **FR-005**: Names and hints MUST NOT claim more than the query returns.

## Honest limits

- The block sample reads whole pages, so rows are clustered and a small table often returns none.
- The column index audit reports definitions, not scan statistics. A view or foreign table returns no rows, indexes created on one partition are not listed under the parent, and `key_position` and `is_key_column` are NULL for expression or predicate use.
- Visibility map figures are estimates as of the last `VACUUM`, `ANALYZE` or DDL.
- Time buckets read the whole table, omit days with no rows and `infinity` or `-infinity` values, bucket a `date` column on the date itself, return at most the newest 100 days, and follow the session `TimeZone` for `timestamptz`.
