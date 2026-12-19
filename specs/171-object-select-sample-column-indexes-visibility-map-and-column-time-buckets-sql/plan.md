# Implementation Plan: Object Tree Quick SQL (`171`)

1. Add the four builders, `has_visibility_map`, `is_temporal_column_type` and `ObjectSqlError::NotTemporalColumn` to `src/query/object_sql.rs` with sidecar tests.
2. Wire actions across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs` and `src/app/update.rs` with sidecar tests.
3. Add live coverage in `tests/postgres_integration.rs` (`JobId(10280)..=JobId(10299)`) and update governed docs.
