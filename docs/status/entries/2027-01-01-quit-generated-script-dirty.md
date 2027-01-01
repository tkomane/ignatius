# Quitting asks about generated scripts that replace editor text - 1 January 2027

- **What was wrong**: loading a generated or overlay script into the editor (object
  definition, server activity cancel/terminate SQL, security audit, schema diff, import
  wizard, routine runner, maintenance ops, query performance, index advisor, and reviewed SQL
  into an empty buffer) called `Editor::set_text`, which calls `mark_saved()`. That cleared
  the modified flag and replaced the saved baseline, so quitting dropped a replaced draft (or
  the generated script itself) without asking.
- **What changed**: split `Editor::replace_buffer` out of `Editor::set_text` and added
  `Editor::replace_text`, which leaves the saved baseline alone and sets `modified = true`.
  All eleven generated/overlay SQL replacement call sites in `src/app/update.rs` now call
  `Editor::replace_text`. File loads (`saved_queries.rs`) and initial starter SQL
  (`cli/interactive.rs`) still call `Editor::set_text`.
- **Still open**: `Model::unkept_drafts_among` checks only the current buffer text against
  history, not undo snapshots, so replacing an unkept draft with text that already appears
  in history would still not trigger a quit question. Also, published
  `release-notes/0.1.0-rc.5.md` was left unchanged.
- **How it was checked**: unit tests in `src/app/editor/tests.rs` and
  `src/app/update/tests.rs`, plus `cargo fmt --check`. No live database or interactive
  terminal run was needed for these pure state-machine tests.
