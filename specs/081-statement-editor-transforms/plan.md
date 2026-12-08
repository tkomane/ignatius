# Implementation Plan: Statement-Level Editor Transforms (`081`)

**Branch**: `feat/m35-statement-editor-transforms`
**Spec**: `specs/081-statement-editor-transforms/spec.md`

## Summary

Add `src/query/statement_ops.rs` + sidecar tests for pure statement-scoped formatting, comment/uncomment involution, CTE wrapping, and copy extraction; wire `Action::{FormatStatement, ToggleStatementComment, WrapStatementInCte, CopyStatementSql}`, `CopyKind::StatementSql`, `ui::review`, `keymap`, `discovery`, and `update`; verify via unit, reducer, discovery, review, and full `xtask verify`/`xtask security`.
