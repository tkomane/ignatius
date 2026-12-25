# Tasks: Structured Type and JSONB Inspector (059)

- [x] T001 Specify requirements, implementation plan and evidence gates.
- [x] T002 Attach structured column metadata with honest raw fallback
  (FR-5901).
- [x] T003 Implement bounded parsers, typed paths and lossless replacements
  (FR-5902, FR-5903, FR-5904).
- [x] T004 Connect the tree and replacement prompt to Cell Detail and the
  guarded reviewed update (FR-5902 through FR-5906).
- [x] T005 Verify parser, reducer, ASCII rendering and synthetic live UPDATE
  behavior, including stale state and optional extension behavior (FR-5907).
- [x] T006 Update the user guide and release/status records alongside source.
- [x] T007 Bind reviewed structured edits to column metadata from the original
  simple query. Verify the patched driver's dependency inventory and the
  original text and edit contracts on the supported PostgreSQL matrix
  (FR-5901, FR-5905 through FR-5907).

Evidence from the integrated source is recorded in
[Wave 43](../../docs/status/archive/2026-11.md#wave-43-milestone-15-and-readiness-checks---19-november-2026).
The original-query and archive inventory checks are recorded in
[Wave 58](../../docs/status/archive/2026-11.md#wave-58-structured-result-column-identity---20-november-2026)
and [Wave 59](../../docs/status/archive/2026-11.md#wave-59-packaged-structured-results-and-terminal-evidence---20-november-2026).
