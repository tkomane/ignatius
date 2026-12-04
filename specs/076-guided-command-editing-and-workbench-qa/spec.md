# Guided command editing and workbench QA

## Prepare and edit psql commands

- **Prepare psql command** in the command palette lists supported commands by
  plain-language intent and syntax. Selection shows the exact command and the
  editor destination. The user can edit the prepared command and choose when
  to run it.
- The command palette and psql picker support arrow or wheel navigation.
  Clicking a visible match selects it in place. A second click on that row
  within the double-click interval stages the same command as Enter. A wheel
  step moves up to three matches, limited to the visible rows. A wheel step
  or resize cancels a pending double-click.
- With mouse capture enabled, the workbench header opens the command palette
  from any pane. Use **Palette**, or **Menu** in a narrow terminal. **Close**
  dismisses a picker without changing the editor. **Keep** dismisses the
  guided directive removal review. The command palette offers undo and redo
  when the focused editor can apply them.
- Below 40x8, the resize warning replaces the picker and suspends editing in
  it. Escape dismisses the picker, the configured quit key exits, and resizing
  to a supported size resumes the selection.
- A blank scratch tab can receive the command. When the active tab contains
  text or belongs to a file, use a new scratch tab. Respect the 16-tab limit.
  Provide an explicit choice to append a watch directive to a compatible
  editor statement.
- **Remove psql command** offers the recognized standalone directive or
  trailing watch directive for review. Accepting the row removes the exact
  source range as one undoable edit and preserves surrounding SQL and line
  endings. Backslashes inside SQL literals, comments, and quoted identifiers
  stay part of the SQL.
- The review wraps the display-safe directive and lets the user scroll to the
  end when it exceeds the viewport. The remove action appears with the final
  review rows. An activation that first detects a resize lets the new frame
  draw. A caret outside the removed text stays with its surrounding SQL. A
  caret inside the deletion moves to its start, and undo restores the
  original caret and text.

## Work with saved SQL

- A saved-query listing, preview, and load refer to the same file, including
  filenames such as `report.sql.sql` and files with an uppercase extension.
  A saved file fits the library's documented read limit after newline
  normalization. Listing errors are visible.
- Open a saved query from the existing searchable list. Preserve a draft and
  an associated file by opening a new tab when necessary. Tab identity and
  editor revision govern async load and save acknowledgements. Save name
  defaults belong to each tab.
- **Remove saved query** searches the same library. The review names the
  selected file within its collection and defaults to keeping it. Explicit
  acceptance after the full filename fits moves it to a sibling ending in
  `.removed`, which can be renamed back. A collision leaves both files
  available. Open editor copies remain usable.
- The snippet library confirms removal by name and keeps a recoverable
  sibling. The review requires space for the complete filename. Capturing
  the editor uses an unused snippet name, preserves the SQL byte for byte
  and reports the actual storage outcome. The configured directory controls
  both operations.
- Both removal reviews identify the raw file version that supplied the
  listing. A changed version keeps its original name and directs the user to
  reopen the library. A readable saved query with invalid UTF-8 remains
  recoverable. If the file cannot be verified after the move, restore it
  when the original path is vacant and otherwise show both paths.

## QA acceptance

- Exercise the editor and saved-query journeys through normal TUI input,
  including cancellation, undo, keyboard and mouse, compact ASCII and colour
  degradation, and clean exit. Run workbench viewport and resource tests.
- Test interrupted PostgreSQL execution on disposable sessions. A server
  FATAL or PANIC response during a statement carries the connection-loss
  outcome and unknown transaction state. Keep delivered SQLSTATE and completed
  preceding results. A local oversized-cell refusal advises verifying write
  effects before attempting another execution.
