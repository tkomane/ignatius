# Tasks: Session State Persistence and Automatic Crash Recovery (Feature 043)

- [x] T001: Implement pure domain engine in `src/recovery/mod.rs` (`RecoveredBuffer`, `RecoveryJournal`, atomic saving, loading, discarding, clean exit marking).
- [x] T002: Add sidecar unit tests in `src/recovery/tests.rs` (serialization round-trip, atomic writes, loading, discarding).
- [x] T003: Register module `pub mod recovery;` in `src/lib.rs` and integrate `SessionRecoveryBanner` in `src/app/model.rs`.
- [x] T004: Register actions `Action::RestoreSession` and `Action::DiscardRecovery` in `src/app/message.rs`, `src/ui/keymap.rs`, `docs/design/keymap.md`, and `README.md`.
- [x] T005: Wire recovery reducers in `src/app/discovery.rs` and `src/app/update.rs` (restoring buffers, discarding); checkpoint and clean-exit policy live in `RecoverySession` and are driven by `src/cli/interactive.rs`.
- [x] T006: Render Dieter Rams Field Industrial crash recovery capsule in `src/ui/widgets/editor.rs`.
- [x] T007: Add scriptable CLI subcommand `ignatius recovery` in `src/cli/mod.rs` (`status`, `restore`, `discard`).
- [x] T008: Add contract integration tests in `tests/session_recovery_contract.rs`.
- [x] T009: Run documentation contract tests and full verification battery (`cargo xtask verify`).
- [x] T010: Update `docs/status.md` and `CHANGELOG.md` with Wave 35 delivery evidence, closing Milestone 9!

## W10 recovery follow-up (2026-11-25)

- [x] T011 Restore the selected draft from its original journal position after
  filtering empty scratch tabs. Exercise cursor, dirty marker, file-backed
  tabs, fallback selection and the visible editor through the restored workspace.

Both selection regressions failed on the base implementation. The fixed build
passed 27 focused unit checks and eight recovery binary contracts. An owned
macOS PTY confirmed `Ctrl+K r` reopened draft A from `[empty, A, B]` and quit
cleanly. [Wave 73](../../docs/status/archive/2026-11.md#wave-73---restore-the-active-editor-draft---25-november-2026)

- [x] T012 Preserve cleared file-backed drafts across the checkpoint, startup
  decision, status and restore paths. Prove the saved file remains intact and
  an empty SQL export points to the lossless JSON route.

The checkpoint and status regressions failed on the base. The fix passed
1,896 library tests and nine recovery binary contracts. An owned macOS arm64
PTY confirmed startup offered the cleared draft, `Ctrl+K r` restored its
empty text, path and dirty marker, and the original file was intact after a
clean quit. [Wave 79](../../docs/status/archive/2026-11.md#wave-79---recover-cleared-file-backed-drafts---25-november-2026)

- [x] T013 Preserve dirty blank file-backed tabs when accepting the crash
  journal after additional edits. Prove safe capacity refusal, exact
  draft and file state, and the ordinary interactive merge.

[Focused tests and macOS PTY evidence](../../docs/status/archive/2026-11.md#wave-87---keep-drafts-cleared-while-recovery-is-pending---26-november-2026)

- [x] T014 Restore the exact split pane pair through a v1 checkpoint and
  filter empty scratch tabs. Verify legacy fallback and preserve the
  previous checkpoint until an atomic replacement succeeds.

[Focused tests and macOS PTY evidence](../../docs/status/archive/2026-11.md#wave-111---restore-both-editor-panes-after-a-crash---26-november-2026)

- [x] T015 Wait for the painted crash-recovery journey and exact journal
  checkpoint before termination. Verify the capsule, clean Ctrl+Q and
  preserved journal bytes, including with delayed PTY startup.

[Crash checkpoint verification](../../docs/status/archive/2026-12.md#crash-recovery-after-a-confirmed-checkpoint-043-t015---5-december-2026)

- [x] T016 Keep a dirty workbench draft available after external Unix SIGTERM.
  Verify exact headless and interactive restore, preserve an undecided journal,
  and record a clean exit on deliberate Quit after acceptance.

[SIGTERM recovery results](../../docs/status/archive/2026-12.md#preserve-drafts-on-unix-sigterm-043-t016---5-december-2026)

- [x] T017 Preserve the missing-tail warning when accepting a truncated draft.
  Verify exact restored bytes, edits and whole-source replacement, Undo and
  Redo, a second crash, and the same headless warning and status count.

[Truncated draft recovery results](../../docs/status/archive/2026-12.md#keep-the-missing-tail-warning-after-recovery-043-t017---5-december-2026)

- [x] T018 Give one workbench ownership of the existing recovery slot until
  exit, warn an editable secondary, guard headless discard and keep the
  pending decision after a failed interactive discard. Verify exact draft
  preservation, release and retry with isolated processes.

[Recovery slot verification](../../docs/status/archive/2026-12.md#protect-the-crash-recovery-slot-043-t018---5-december-2026)
