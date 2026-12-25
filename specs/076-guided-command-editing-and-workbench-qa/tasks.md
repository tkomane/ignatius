# Tasks

- [x] T001 Integrate the preserved workbench QA changes on current main.
- [x] T002 Share the psql command catalogue and exact lexer spans.
- [x] T003 Provide guided preparation and undoable directive removal.
- [x] T004 Round-trip saved-query identity and make removal recoverable.
- [x] T005 Protect file and draft identity across tabs, confirmations, and acknowledgements.
- [x] T006 Exercise live backend loss and oversized write-result recovery in disposable PostgreSQL.
- [x] T007 Verify the rendered journeys, resource measurements, and full local gates.
- [x] T008 Confirm snippet removal and prove collision-safe capture and truthful outcomes.
- [x] T009 Preserve the caret through guided removal and keep the action with
  the final review rows. Verify wrapping, scrolling, resizing, mouse
  selection, cancellation and undo through the editor and real PTY.
- [x] T010 Verify saved-query and snippet removal against the reviewed version
  when another instance or an external editor changes the named file.
- [x] T011 Scroll command picker matches with the wheel and keep visible match
  rows stationary on selection. Verify mouse and keyboard staging through a
  compact PTY, including undo, clean exit and resized input guards.
- [x] T012 Open and dismiss the guided pickers by mouse. Drive prepare,
  review, keep, remove and undo through the normal palette in a real PTY.
  Verify that the compact entry and safety labels stay visible.
- [x] T013 Show the selected command and its actual destination at the
  minimum size and in a wide, short terminal. Verify the tab-limit notice,
  stale destinations, and keyboard and mouse staging after resizing.
- [x] T014 Show the active staging and removal keys beside available guided
  edits at 40x8. Keep unavailable actions unadvertised and verify a remapped
  Keep key, long review, undo and exit in a keyboard-only PTY.
- [x] T015 Show a complete working Palette key in the idle keyboard-only
  footer. Verify configured aliases, chord fallback, footer priority and entry
  from the editor and retained results at 40x8.
- [x] T016 Keep the dismissal hint visible when the command palette opens from
  the Editor at 40x8 or above Help or Notice Details. Verify the configured
  key, workbench rails, and the usable match area.
- [x] T017 Keep the configured Cancel key visible during a running query at
  40x8. Verify a shorter alias, pane border fallback, concurrent layout
  feedback, the pending state, and server-confirmed cancellation and reuse of
  the connection.
- [x] T018 Show the active dismissal and selected Keep or Move key for saved
  query removal at 40x8. Keep the exact target reviewable, preserve click
  and resize behavior, and verify stale-file and recovery safeguards.
- [x] T019 Keep connection loss, the unknown query outcome and the unknown
  transaction state visible at 40x8. Verify the diagnostic route against a
  disposable session that disconnects during execution.
- [x] T020 Preserve completed batch results and the delivered SQLSTATE when
  the current connection and job end during a later statement. Verify no
  replay, stale event rejection and retention of the previous refresh snapshot.
- [x] T021 Keep a retained data row visible at 40x8 when the result grid
  can fit the column names and the row after safety disclosures. Verify
  keyboard paging, pointer geometry, both densities and resizing.
- [x] T022 Show the active tab's Save default in the idle editor at 40x8 and
  at full width. Verify it matches the Save prompt, follows the selected tab,
  preserves the draft and stays with an open copy when its saved file moves.
- [x] T023 Show the active confirm and dismissal keys in named prompts at
  40x8. Verify remapped and unbound keys and preserve a usable input row.
- [x] T024 Distinguish similar filenames when opening saved queries in a
  40x8 workbench. Verify compact ASCII and Unicode rendering, exact open
  identity, and preservation of the earlier draft.
- [x] T025 Keep the active Close key visible in Prepare at 40x8. Verify a shorter
  configured alias, a long border fallback, a footer notice and no-match
  filtering. Press the advertised keys and confirm the draft survives.
- [x] T026 Render the full removal target using actual cell widths. Verify
  that compact command review waits for the last row, Undo restores text
  and caret, and saved-query and snippet Move wait for all filename rows to fit.
- [x] T027 Keep the filter in focus when Enter has no choice in Prepare,
  Saved Queries and Remove Saved Query. Verify filter recovery, the selected
  action and the original draft at 40x8, plus an in-flight library listing.
- [x] T028 Recover idle workbench geometry when the resize notification is
  missing. Verify compact, too-small and restored layouts without key input,
  and preserve the existing resize checks for queued events.
- [x] T029 Require the painted compact Editor header before activating the
  two Prepare destinations at 80x8 in the guided PTY contract.
- [x] T030 Exercise guided Prepare, Keep, Remove, Undo, explicit Run and
  clean quit on the Windows CI build through an owned ConPTY. Verify the
  painted destination, isolated fixture bytes and owned process cleanup.
- [x] T031 Show the complete reason when Remove psql command has no valid
  directive to review. Keep the row searchable and the filter usable. Verify
  keyboard and mouse acceptance for unavailable and recognized directives.
- [x] T032 Reduce repeated editor parsing during large-draft repaint. Verify
  syntax, delimiter and statement markings and compare frame timings.
- [x] T033 Rank the exact prepared directive first. Verify related
  catalogue matches, both watch destinations and compact staging without
  execution or changes to the original draft.
- [x] T034 Exercise the compact connection-loss diagnostic and retained
  prefix through an owned PTY and PostgreSQL Unix socket. Wire the exact
  journey into ordinary Linux CI and verify terminal restoration.
- [x] T035 Discover and run local staged commands while disconnected.
  Verify the compact palette and remapped Run key, preserve the prior draft,
  and keep server-dependent commands and busy execution correctly gated.
- [x] T036 Edit a psql directive's argument in a guided, validated prompt.
  Exercise catalogue patterns, toggles, watch intervals, cancellation, undo,
  redo, stale source refusal, compact terminal input and the Windows ConPTY
  Apply and Undo journey.
- [x] T037 Bind Save confirmation to its reviewed editor tab and revision.
  Deliver a pending saved-query Open response with Save visible. Verify
  both drafts and associations and reopen Save on the intended tab.
- [x] T038 Repair one invalid psql argument in the guided field. Verify
  invalid toggle, pattern and watch values, strict Apply, compact repair and
  exact Undo. Exercise recovery through Windows ConPTY and preserve explicit
  Run and Remove eligibility.
- [x] T039 Make compact argument resize verification deterministic. Use the
  PTY for visible validation, warning, resume, Apply and Undo/Redo. Hold the
  backend size fixed when verifying suppressed input at the runtime boundary.
  Confirm the restored wide frame before quitting the live backend-loss
  journey and include restoration markers in timeout diagnostics.
- [x] T040 Review and remove a directive with one recoverable invalid argument.
  Verify eligibility, exact removal and Undo at 40x8. Preserve surrounding SQL,
  whitespace, caret and watch state. Keep ambiguous drafts ineligible for
  recovered removal and preserve strict Run validation.
- [x] T041 Stage a psql command with its argument directly from Prepare.
  Verify the exact destination, default Stage, validation, Cancel back to the
  same filter, one Undo, stale and full tab handling, and compact keyboard and
  pointer controls. Execute only through the separate Run action. Replay
  preparation and staging in the existing native Windows ConPTY journey.
- [x] T042 Bind saved-query Open to the listed path and raw file version.
  Refuse a changed, removed or unreadable target without changing the draft.
  Verify a same-length external edit after a painted preview, then reopen
  the library and open the new version as a separate editor tab.
- [x] T043 Review occupied saved-query destinations before a destructive
  Save. Allow direct creation and updates to a known unchanged file. Protect
  the editor, existing bytes and competing files through confirmation and
  no-clobber publication. Verify compact keyboard and mouse controls, stale
  source and destination, and suspended Save at undersized geometry.
- [x] T044 Require a painted wide frame before quitting the compact Save PTY.
  Reproduce the stale-frame match and verify the new predicate, Ctrl+Q,
  terminal restoration and exact saved and original bytes. Require the common
  offline diagnostic before ConPTY editing for either refusal or timeout.
- [x] T045 Complete standalone psql command names in place. Verify exact
  name ranking, offline suggestions, untouched arguments, one Undo, keyboard
  and pointer acceptance and the compact terminal journey.
- [x] T046 Keep saved queries and snippets in place when redaction hides
  the filename. Verify safe picker labels, the visible Keep action, no Move
  after keyboard or pointer input and unchanged files through a compact PTY.
- [x] T047 Keep invalid saved-query names available for correction. Verify
  shared name parsing, inline feedback, stale-source dismissal, no write
  on invalid input and an exact compact keyboard and mouse Save after
  correction.
- [x] T048 Observe painted removal reviews before resizing the redacted
  filename PTY. Verify Keep on the painted compact review and preserve the
  original files, safe snippet tab and terminal restoration.
- [x] T049 Edit Save names and psql arguments at a visible caret. Verify
  grapheme movement and deletion, redaction, mouse placement, compact
  input, exact Save and Apply results, and Undo in the editor.
- [x] T050 Insert snippets at the current editor caret as one edit. Verify
  exact surrounding bytes, CRLF and large library bodies, tab identity,
  dirty state, Save and Undo. Keep empty and full-tab refusals visible.
- [x] T051 Preserve the original LF and CRLF separators when moving SQL
  lines. Verify mixed separators, a final empty or unterminated line, UTF-8
  caret placement, boundary no-ops, Undo and exact captured bytes in a PTY.
- [x] T052 Keep parameterized SQL out of guided watch append and refuse
  companion and standalone watch before prompting or sending SQL. Verify
  ordinary prompting, an existing timer and literal colon syntax.
- [x] T053 Treat CRLF as one line break for caret movement, deletion,
  comments, display and pointer hits. Verify local line endings on Enter
  and Duplicate line, conflicting moves, exact catalogue insertion, Undo
  and compact resize.
- [x] T054 Refuse a companion or standalone watch when its SQL requires
  production confirmation. Verify that pending review belongs to
  ordinary Run, a read watch can poll, and an earlier watch resumes.
- [x] T055 Resolve a statement-run watch in the full draft. Verify the
  preceding SQL target, ordinary SQL caret, batch scope, malformed
  directives, first-iteration editor position and an owned socket PTY.
- [x] T056 Preserve exact quick SQL and palette bytes at the editor caret.
  Verify quoted CR and CRLF names, all four generators, existing insertion
  bounds, an owned socket SELECT, preserved source and one Undo.
- [x] T057 Leave server-generated columns to PostgreSQL when staging INSERT.
  Verify the writable-only prompt, both identity modes, generated expression
  columns, the default-only form, explicit Run and the resulting rows.
- [x] T058 Explain the existing 64-name limit before staging a wide INSERT.
  Verify the 64/65 boundary, generated omissions, visible compact guidance,
  direct binding and unchanged editor state.
- [x] T059 Guide Prepare, Edit arguments and Remove for existing watches.
  Verify unavailable append, the standalone destination, same-line target
  refusal, direct guidance, exact draft and caret, and lexical controls.
- [x] T060 Keep caret and unsaved status readable at 40x8. Balance the full
  title, compact coordinates and recovery warning. Confirm a genuine compact
  frame before sending the wide INSERT fixture's direct key binding.
- [x] T061 Find guided psql actions by intent from the main palette. Retain
  the reviewed destination and distinguish the watch variants. Refuse
  confirmation after a rejected argument paste, then verify correction,
  single-click Remove and Undo at 40x8.

Hosted CI and CodeQL acceptance is recorded on the delivery pull request.
[Guided command discovery and confirmation verification](../../docs/status/archive/2026-12.md#find-and-confirm-guided-psql-edits-076-t061---5-december-2026)
[Compact editor status verification](../../docs/status/archive/2026-12.md#keep-editor-status-visible-at-40x8-076-t060---5-december-2026)
[Guided removal verification](../../docs/status/archive/2026-12.md#guided-command-removal-reviews-the-full-directive-076---4-december-2026)
[Saved SQL removal verification](../../docs/status/archive/2026-12.md#saved-sql-removal-checks-the-reviewed-version-076---4-december-2026)
[Picker navigation verification](../../docs/status/archive/2026-12.md#guided-command-picker-mouse-navigation-076-t011-012-t048---4-december-2026)
[Mouse editing verification](../../docs/status/archive/2026-12.md#mouse-route-through-guided-psql-editing-076-t012---4-december-2026)
[Selected destination verification](../../docs/status/archive/2026-12.md#selected-psql-command-destinations-076-t013---4-december-2026)
[Guided key verification](../../docs/status/archive/2026-12.md#visible-keys-for-guided-psql-editing-076-t014---4-december-2026)
[Keyboard-only palette entry verification](../../docs/status/archive/2026-12.md#keyboard-only-command-palette-entry-076-t015---4-december-2026)
[Compact command palette controls verification](../../docs/status/archive/2026-12.md#compact-command-palette-controls-076-t016---4-december-2026)
[Running Cancel verification](../../docs/status/archive/2026-12.md#visible-cancel-while-a-query-runs-076-t017---4-december-2026)
[Saved-query review key verification](../../docs/status/archive/2026-12.md#saved-query-review-keys-076-t018---4-december-2026)
[Connection-loss verification](../../docs/status/archive/2026-12.md#connection-loss-and-retained-results-076-t019-t020---4-december-2026)
[Compact Results verification](../../docs/status/archive/2026-12.md#data-rows-in-compact-results-076-t021---4-december-2026)
[Editor Save default verification](../../docs/status/archive/2026-12.md#save-defaults-in-the-editor-076-t022---4-december-2026)
[Named prompt key verification](../../docs/status/archive/2026-12.md#named-prompt-keys-076-t023---4-december-2026)
[Compact saved-query verification](../../docs/status/archive/2026-12.md#compact-saved-query-choices-076-t024---4-december-2026)
[Prepare dismissal verification](../../docs/status/archive/2026-12.md#prepare-dismissal-at-40x8-076-t025---4-december-2026)
[Complete removal review verification](../../docs/status/archive/2026-12.md#complete-removal-reviews-076-t026---4-december-2026)
[Empty picker focus verification](../../docs/status/archive/2026-12.md#empty-guided-picker-focus-076-t027---5-december-2026)
[Idle viewport recovery verification](../../docs/status/archive/2026-12.md#idle-viewport-recovery-076-t028---5-december-2026)
[Compact frame test verification](../../docs/status/archive/2026-12.md#prepare-pty-waits-for-compact-layout-076-t029---5-december-2026)
[Windows guided editing verification](../../docs/status/archive/2026-12.md#guided-commands-through-windows-conpty-076-t030---5-december-2026)
[Remove eligibility verification](../../docs/status/archive/2026-12.md#remove-command-eligibility-in-the-palette-076-t031---5-december-2026)
[Large-draft rendering verification](../../docs/status/archive/2026-12.md#large-draft-editor-rendering-076-t032---5-december-2026)
[Exact Prepare matching verification](../../docs/status/archive/2026-12.md#exact-psql-command-matches-in-prepare-076-t033---5-december-2026)
[Compact connection loss verification](../../docs/status/archive/2026-12.md#compact-terminal-recovery-after-connection-loss-076-t034---5-december-2026)
[Offline Run discovery verification](../../docs/status/archive/2026-12.md#offline-run-discovery-for-local-psql-commands-076-t035---5-december-2026)
[Guided argument editing verification](../../docs/status/archive/2026-12.md#guided-psql-argument-editing-076-t036---5-december-2026)
[Reviewed Save source verification](../../docs/status/archive/2026-12.md#save-confirmation-for-the-reviewed-editor-076-t037---5-december-2026)
[Guided psql argument repair verification](../../docs/status/archive/2026-12.md#guided-repair-of-invalid-psql-arguments-076-t038---5-december-2026)
[Argument resize verification](../../docs/status/archive/2026-12.md#compact-argument-resize-verification-076-t039---5-december-2026)
[Invalid directive removal verification](../../docs/status/archive/2026-12.md#guided-removal-of-invalid-psql-arguments-076-t040---5-december-2026)
[Prepare argument verification](../../docs/status/archive/2026-12.md#arguments-directly-in-prepare-076-t041---5-december-2026)
[Reviewed Open verification](../../docs/status/archive/2026-12.md#saved-query-open-checks-the-reviewed-version-076-t042---5-december-2026)
[Reviewed Save verification](../../docs/status/archive/2026-12.md#review-occupied-saved-query-destinations-076-t043---5-december-2026)
[Save PTY restoration verification](../../docs/status/archive/2026-12.md#wait-for-the-wide-save-frame-before-quitting-076-t044---5-december-2026)
[Completion and file review verification](../../docs/status/archive/2026-12.md#complete-psql-commands-and-review-file-removals-076-t045-t046---5-december-2026)
[Save name correction verification](../../docs/status/archive/2026-12.md#keep-an-invalid-save-name-editable-076-t047---5-december-2026)
[Painted removal review verification](../../docs/status/archive/2026-12.md#wait-for-painted-file-removal-reviews-076-t048---5-december-2026)
[Guided prompt caret verification](../../docs/status/archive/2026-12.md#edit-save-names-and-psql-arguments-at-the-caret-076-t049---5-december-2026)
[Snippet insertion verification](../../docs/status/archive/2026-12.md#insert-snippets-at-the-editor-caret-076-t050---5-december-2026)
[SQL line move verification](../../docs/status/archive/2026-12.md#preserve-line-separators-when-moving-sql-076-t051---5-december-2026)
[Named parameter watch verification](../../docs/status/archive/2026-12.md#keep-named-parameters-out-of-watch-scheduling-076-t052---5-december-2026)
[CRLF editing verification](../../docs/status/archive/2026-12.md#treat-crlf-as-one-editing-boundary-076-t053---5-december-2026)
[Production watch review verification](../../docs/status/archive/2026-12.md#keep-a-watch-separate-from-one-time-production-review-076-t054---5-december-2026)
[Statement watch verification](../../docs/status/archive/2026-12.md#run-the-watch-selected-in-the-editor-076-t055---5-december-2026)
[Catalogue SQL verification](../../docs/status/archive/2026-12.md#preserve-exact-catalogue-sql-in-the-editor-076-t056---5-december-2026)
[Generated INSERT verification](../../docs/status/archive/2026-12.md#generate-insert-templates-with-server-defaults-076-t057---5-december-2026)
[Wide INSERT verification](../../docs/status/archive/2026-12.md#explain-the-wide-insert-limit-before-staging-076-t058---5-december-2026)
[Guided watch verification](../../docs/status/archive/2026-12.md#guide-watch-edits-for-existing-directives-076-t059---5-december-2026)
