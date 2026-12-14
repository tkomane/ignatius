# Implementation Plan: Statement DISTINCT/RETURNING Toggles, JSONB Aggregation Wrap, and PL/pgSQL DO Block Wrap (`108`)

**Branch**: `feat/m62-statement-distinct-returning-json-agg-and-do-block` | **Date**: 2026-12-14 | **Spec**: `specs/108-statement-distinct-returning-json-agg-and-do-block/spec.md`

## Architecture Decisions

1. **Lexer-Safe Top-Level Token Toggling**: Reuse `scan_top_level_tokens`, `split_leading_line_comments`, `ends_with_line_comment`, and `ensure_post_edit_within_limit` in `src/query/statement_ops.rs` so `DISTINCT ON (...)` and custom `RETURNING` projections refuse safely without corrupting nested subqueries or comments.
2. **Collision-Free Dollar Quoting**: `wrap_statement_in_do_block_at` probes `$$`, `$do$`, `$do_1$`, ... until finding a delimiter absent from the statement body and separates trailing `--` comments from the inner `;`.
3. **TEA Offline Single Undo**: Wire all four actions through `transform_active_statement` in `src/app/update.rs` with zero database side effects.
