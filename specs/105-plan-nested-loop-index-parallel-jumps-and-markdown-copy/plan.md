# Implementation Plan: Query Plan Nested Loop, Index Scan, Parallel Jumps, and Markdown Copy (`105`)

**Branch**: `feat/m59-plan-nested-loop-index-parallel-jumps-and-markdown-copy` | **Date**: 2026-12-14 | **Spec**: `specs/105-plan-nested-loop-index-parallel-jumps-and-markdown-copy/spec.md`

## Architecture Decisions

1. **Pure Plan Predicates & Markdown Table**: Keep `is_nested_loop`, `is_index_scan`, `is_parallel_node`, path collectors, and `render_markdown` pure in `src/query/plan.rs` with cell sanitization (`sanitize_for_display`, pipe escaping `\|`, newline folding) and `MAX_PLAN_JSON_BYTES` bounds.
2. **PlanView Navigation**: Reuse `PlanView::jump_to_next_in` so `jump_to_next_nested_loop`, `jump_to_next_index_scan`, and `jump_to_next_parallel` share deterministic preorder traversal, wrap-around, and collapsed-ancestor expansion.
3. **TEA & Review Boundary**: Route `CopyPlanMarkdown` through `queue_plan_copy_review` and `copy_payload_for_candidate` under the opt-in OSC 52 review gate, re-validating `connection_generation`, `node_count`, and `analyzed` flag upon confirmation.
