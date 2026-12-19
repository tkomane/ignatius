# Implementation Plan: Results Table Exports (`172`)

1. Add `build_table_upsert_sql`, `build_typed_values_cte`, `build_result_create_table_sql` and `TABLE_EXPORT_TOO_LARGE` to `src/query/copy_sql.rs` with sidecar tests.
2. Wire actions and `CopyKind` variants across `src/app/`, `src/ui/keymap.rs` and `src/ui/review.rs`, reusing `map_insert_columns` through `infer_insert_target`, with sidecar tests.
3. Replay the generated statements live in `tests/postgres_integration.rs` (`JobId(10300)..=JobId(10319)`) and update governed docs.
