# Implementation Plan: Result Column Visibility and Projection SQL (`092`)

1. Pure core (`src/app/grid.rs`, `src/query/copy_sql.rs` + sidecar `tests.rs`): add `GridCommand::{HideSelected, ShowAllColumns}`, `ResultGridState::show_all_columns`, `build_quoted_column_name`, and `build_quoted_column_list`.
2. TEA & UI (`src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`): register `hide-result-column`, `show-all-result-columns`, `insert-result-column-name`, and `insert-visible-column-list`, wire availability/prerequisites, add `"Hide selected column"` & `"Show all columns"` to `grid_control_entries`, and implement shared `insert_result_column_sql`.
3. Verification & docs: add unit, discovery, and reducer tests; sync governed docs (zero em/en dashes); run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
