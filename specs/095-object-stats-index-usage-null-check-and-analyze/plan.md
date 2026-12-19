# Implementation Plan: Object Tree Health Stats, Index Usage, NULL Check, and Analyze SQL (`095`)

1. Pure SQL builders (`src/query/object_sql.rs` + sidecar `src/query/object_sql/tests.rs`): add `escape_sql_string`, `build_table_stats_sql`, `build_index_usage_sql`, `build_column_null_check_sql`, and `build_analyze_template_sql`.
2. Live PostgreSQL verification (`tests/postgres_integration.rs`): test all four generated SQL statements against a live PostgreSQL fixture table.
3. TEA & UI (`src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`): register `ObjectTableStats`, `ObjectIndexUsage`, `ObjectColumnNullCheck`, and `ObjectAnalyzeTemplate` (`object-table-stats`, `object-index-usage`, `object-column-null-check`, `object-analyze-template`), palette entries, discovery rules, and single-undo drafting.
4. Verification & docs: focused unit/discovery/reducer tests, doc sync (zero em/en dashes), `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
