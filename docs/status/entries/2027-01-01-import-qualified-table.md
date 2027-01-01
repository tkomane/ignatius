# Qualified table names in `ignatius import` - 1 January 2027

`ignatius import --table schema.name` failed without a clear reason because
`--schema` defaulted to `public` and `--table` was not parsed: Ignatius sent
`COPY "public"."schema.name"`, and PostgreSQL's error text was omitted to
protect input values, leaving only `COPY import failed` with `SQLSTATE 42P01`.

- **Changed**: `ImportArgs.schema` in `src/cli/mod.rs` is now `Option<String>`
  (defaulting to `public` only when `--table` is unqualified). A new
  `resolve_import_target` helper reuses `parse_typed_object_name`
  (`parse_object_name` in `src/query/identifiers.rs`) so `import --table
  schema.name` and quoted forms such as `"my.schema"."my table"` split cleanly
  before reading the file or connecting. An empty `--schema` or a `--schema`
  that conflicts with a qualified `--table` (including `--schema public --table
  other.name`) is refused with exit `2`.
- **Unchanged**: `TransferOperation::Import.error` still omits PostgreSQL's
  server error text to protect input values. `export` and the workbench import
  wizard already handle schema and table separately and were left unchanged.
  Published `release-notes/0.1.0-rc.5.md` was left unchanged.
- **Docs**: Updated `docs/support/compatibility.md` under "Bulk import
  transactions" and the `--table` / `--schema` help text in `ImportArgs`.
- **Verification**: Recorded in the pull request / handoff summary (unit tests
  in `src/cli/tests.rs`, CLI contract tests in `tests/cli_contract.rs`, live
  PostgreSQL test in `tests/transfer_contract.rs`, and `cargo fmt --check`).
