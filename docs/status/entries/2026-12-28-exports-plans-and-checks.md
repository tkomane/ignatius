# Exports, plans and checks that left something out - 28 December 2026

- **YAML and TOML copies** (`yaml_scalar` in `src/query/copy_sql.rs`): `0x1F`, `1_000` and `.inf` were written without quotes, so a reader took the text for a number. A line separator or DEL inside a value changed it or made the file unreadable. Two columns of one name gave a file that TOML refuses and a YAML reader cuts down to the last one. Such a result is now refused, as the JSON copies do. The YAML copy of a plan uses the same function.
- **`toggle-statement-explain`** (`src/query/statement_ops.rs`): after a block comment it cut the first characters of the comment instead of `EXPLAIN`.
- **Synthetic data** (`src/seed/mod.rs`): CSV and JSON lines doubled an apostrophe and dropped one at the end. CSV did not quote a column name or a line break. A choice between a few values used only the low bits of the generator, which repeat after a few steps, so a column of an enum with four values could hold two of them. The rows for a given `--seed` are different now. The summary named the first column "SAMPLE PRIMARY KEY".
- **Partition plans** (`src/postgres/partition.rs`): the limit of 5000 partitions counted those of the whole schema, so a plan could miss an expiry without a word. The plan now reads the one table, and refuses it when it has more.
- **DROP in the definition panel** (`every_overload` in `src/postgres/metadata.rs`): the statement named a routine without its arguments. PostgreSQL refuses that when there are overloads, and skips a procedure with a notice. There is one statement for each overload now, and none for an aggregate, which the text does not make again.
- **Built-in routine checks** (`src/routine/mod.rs`): the checks for a missing `WHERE` and `USING` read one line, and called an unnamed parameter, or one written in other case, unused.
- **Routine results** (`src/postgres/session.rs`): a call that returned no row had no column names.
- **Snippets and saved queries**: `snippet add` replaces the file of that name and leaves the target of a link alone, refuses the names that removal refuses, and keeps a title or description of two lines out of the SQL. Tags and snippet descriptions are redacted like the texts beside them.
- **Schema documents and diagrams**: `docs` says that it is incomplete when a schema has more than 5000 indexes, constraints, policies or references. A partial unique index no longer makes a foreign key one-to-one.
- **Screens**: the transaction and wraparound lists, and the nodes of a single plan, show the selected row in a short terminal. The query of a waiting client keeps its words apart and wraps. The checkpoint ratio has one threshold for its colour and its words. The guide after `Ctrl+K` leaves out a key that the configuration binds by itself, because it cannot be reached.
- **Tests that could not fail**: the second page in `tests/crud_contract.rs`, the kept partition in `tests/partition_contract.rs`, certificate verification in `tests/bench_session_contract.rs`, the order of `DROP` in `tests/postgres_integration.rs` and three chords in `tests/documentation_matches_the_build.rs`.
- **Reproduced first** on `f517fc85`: the partition plan with 5101 partitions, the `DROP`, the seed exports, the snippets and the routine checks on PostgreSQL 14, the YAML with PyYAML 6.0.3. The rest is by tests. Each new test failed with its fix taken out.
- **Still open**:
  - `snippet add` still replaces a snippet of the same name without asking.
  - Procedures and aggregates are listed as functions in the object tree.
  - Box and `psql` table copies, and some lists, are misaligned with wide characters.
- **Verification**: library tests, and the focused integration tests on PostgreSQL 14. Full suite and QA: recorded in the pull request.
