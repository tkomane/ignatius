# Guided command editing and workbench QA

## Prepare and edit psql commands

- The editor's explicit completion shortcut offers supported psql command
  names when the caret is in the first token of a standalone directive,
  including a lone backslash. The current literal prefix filters the list
  and an exact name ranks first. Suggestions are available offline. Accept
  from the visible popup by keyboard or pointer to replace the command name
  in the current tab. Preserve the argument, terminator, and line endings.
  A changed name is one undoable edit. Execution remains a separate action.
  Unsupported names with no match, ambiguous tokens and argument positions
  offer no command edit. SQL completion still applies to ordinary SQL.
- **Prepare psql command** in the command palette lists supported commands by
  plain-language intent and syntax. Recognized intents and supported command
  spellings also surface Prepare in the main palette, after an exact action
  name. Choosing Prepare carries that search into the picker. Opening it by
  name or its direct binding opens the full list. Selection shows the exact
  command and editor destination together, including at 40x8 and in a wide
  terminal with only eight rows. The user can edit the prepared command and
  choose when to run it. Show the active **Stage** key when the selected edit
  is available, including with mouse capture off. A missing match, stale
  review or standalone command that needs a free tab withholds **Stage**.
- An exact catalogue directive ranks ahead of similar commands in Prepare. Typing
  `\watch` selects Append when the draft can be watched and selects the
  standalone `\watch` otherwise. Typing `\watch stop` selects the stop
  command. Bare `watch` returns the available watch variants, and
  `repeat query` ranks the standalone command first. Fuzzy search finds
  commands by purpose or syntax. An explicit leading destination constrains
  the match when the search starts with `current tab`, `current scratch tab`
  or `new scratch tab`.
- When the selected command accepts an optional argument and its destination
  is available, Prepare offers **Arguments**. Use the displayed focus key or
  click the control to open the field. The field shows the same command and
  destination, accepts typed or pasted input, and keeps validation feedback
  visible until the next accepted edit. An outstanding error withholds
  Stage and Apply. A no-op deletion, caret movement or empty paste leaves
  the feedback visible and Cancel available. Stage applies the command and
  argument together as one undoable draft edit. An empty field stages the
  default. Cancel returns to the previous filter and selection. Direct
  Stage, including double-click, stages the selected default. A changed
  source or scratch destination
  needs a new review. A resize that first arrives with an action draws the
  new frame before opening the field or staging its value.
- After Stage returns to the editor, the notice confirms the draft edit.
  While disconnected, **Run the whole buffer** stays available for recognized
  standalone help and display commands, and for a stop directive when a
  watch is active. The editor offers the configured Run key when the
  action is available and the footer has room. SQL, catalogue commands
  and starting a watch require a usable connection. A busy query keeps
  its existing controls.
- **Edit psql arguments** in the palette opens the existing editor directive's
  argument. Support catalogue patterns, display toggles and starting-watch
  intervals, including a trailing watch after SQL. The prompt shows the
  command and current argument and selects that value for replacement.
  A standalone invisible character is shown as a Unicode escape. Typing or
  pasting a single line replaces the selection. Clear the field to omit an
  optional argument. Show invalid input beside the field and retain it for
  correction. The same field opens with an error when a supported directive
  has one complete argument token that fails validation. Recovery requires
  an unambiguous argument boundary and an ordinary terminator or line end.
  A help, connection info or stop directive has no editable argument.
- Apply replaces the exact argument in the reviewed tab. Preserve the command,
  surrounding SQL, spacing outside the argument, semicolon and line endings.
  Validate the proposed argument against the existing command syntax. Apply
  creates one undoable draft edit and leaves the watch and query state alone.
  Run remains a separate action. An unchanged argument keeps the original
  caret and history. Cancel leaves the draft intact. When mouse capture is
  enabled, Apply and Cancel also work by click.
  Below 40x8, the resize warning replaces the argument prompt and suspends
  edits. Apply first observing a resize lets the next frame paint.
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
- With mouse capture disabled, the idle workbench footer keeps a complete
  **Palette** shortcut visible when one fits beside status and transaction
  state, including at 40x8 in the editor and retained results. Prefer an
  active direct key and offer a working chord if no direct key fits. The
  search path yields when it would crowd the shortcut. Active queries,
  overlays, filters and transient notices keep their own footer priority.
- The command palette fits between the workbench header and footer, including
  when opened over Help or Notice Details. At 40x8 it keeps the filter and at
  least one match or the empty message visible. Show the configured **Close**
  key inside the palette if the footer lacks room. Show **Choose** beside the
  matches if a selection is available and the footer omits its key. Dismissing
  the palette restores the previous surface and preserves the editor.
- **Prepare psql command** shows a complete configured **Close** shortcut
  at 40x8. Use a dismissal alias that fits in the footer or show the binding
  in the picker border when the footer is full. Keep Close visible while
  a filter has no matches and preserve the current draft on dismissal.
  Enter with zero matches keeps the filter active so the user can correct it.
- While the workbench owns input and a query is running, show a complete
  active **Cancel** shortcut at 40x8. An alias that fits takes priority over
  the search path. If the footer is full, use a pane border and preserve the
  elapsed time, transaction state and any layout notice. After cancellation
  is requested, show it as pending until the execution reports its outcome.
- Below 40x8, the resize warning replaces the picker and suspends editing in
  it. The configured dismissal key still closes the picker, the configured
  quit key exits, and resizing to a supported size resumes the selection.
  If an idle workbench misses a resize notification, it refreshes from the
  current terminal dimensions. Queued input follows its existing size checks.
- An empty scratch tab without a file or saved-query name can receive the
  command. When the active tab contains text or has either association, use a
  new scratch tab. At the 16-tab limit, tell the user when the selected command
  needs a free tab.
  Provide an explicit choice to append a watch directive to a compatible
  editor statement in the current tab. The Append choice requires a read
  statement without named parameters or an existing live watch directive,
  including a watch before a trailing comment. The standalone choice describes
  repeating the last query. If the reviewed scratch destination
  changes while the picker is open, require a fresh selection. If Enter first
  detects a resize, draw the new frame before accepting another activation.
- **Remove psql command** offers the recognized standalone directive or
  trailing watch directive for review. Accepting the row removes the exact
  source range as one undoable edit and preserves surrounding SQL and line
  endings. Backslashes inside SQL literals, comments, and quoted identifiers
  stay part of the SQL.
- Remove also reviews a directive when the argument editor can recover its one
  invalid token. A trailing invalid watch is eligible only when the SQL lexer
  finds a single live watch candidate. Preview, Keep, exact removal and Undo
  have the same behavior for both forms. Run still validates the original
  syntax, and removing a draft directive leaves any active watch running.
- Repeated live `\watch` tokens on the target line make guided argument
  editing and removal unavailable. Show `Repeated \watch. Edit the line.`
  in the search and for a direct action. Keep the filter, draft and caret
  intact. A valid trailing watch on a separate line stays eligible.
  The same lexer protects quoted and commented lookalikes.
- Keep **Remove psql command** searchable when the editor has no directive
  to review. Show **No psql command to remove** in full at 40x8, retain the
  filter and **Close**, and withhold **Choose** for that row. Enter and
  double-click keep the palette open. The existing removal review opens for
  a recognized directive.
- The review wraps the display-safe directive using the renderer's grapheme
  cell widths and lets the user scroll to the end when it exceeds the
  viewport. It spells out a standalone invisible or too-wide grapheme with
  Unicode escapes so its code points can be reviewed. The active
  **Remove command** key appears with the final rows of a current review.
  The displayed Remove row also accepts one click when mouse capture is on.
  Repeat clicks on the same action area during the double-click interval
  keep the editor focused.
  The **Keep** key follows the active dismissal binding throughout. An
  activation that first detects a resize lets the new frame draw. A caret
  outside the removed text stays with its
  surrounding SQL. A caret inside the deletion moves to its start, and undo
  restores the original caret and text.

## Work with saved SQL

- A saved-query listing, preview, and load refer to the same file, including
  filenames such as `report.sql.sql` and files with an uppercase extension.
  A saved file fits the library's documented read limit after newline
  normalization. Listing errors are visible.
- Open uses the exact path and bounded file contents captured for its list
  entry. If the file changes or disappears after listing, preserve the current
  editor and ask for a fresh view of the library before opening. No SQL is
  loaded from an unverified preview.
- In the saved-query open and removal lists, Enter with no match keeps the
  current filter in focus, including while the library is loading. Show
  choice instructions when a matching row is available.
- Open a saved query from the existing searchable list. When the SQL preview
  has no room, give the name the space used by the repeated category. Keep
  at least two match rows available at 40x8. Show the full name when it fits
  and keep both ends visible when it needs to be shortened. Fit complete
  instructions in the title. Search the full name and open the selected
  file. Preserve a draft and an associated file by opening a new tab when
  necessary. Tab identity and editor revision govern async load and save
  acknowledgements. The Save prompt binds the suggested name to the current
  tab and revision. The same source must be active to submit the write. A
  changed source closes the prompt and asks the user to reopen Save query.
  Save name defaults belong to each tab. The idle editor
  shows the active default on its bottom border, where space allows. A
  complete **Save default set** cue stands in for a long name. Preserve the
  tab title, caret and edit area.
  The default follows the tab and stays visible for an open copy after the
  library file is moved. Layout notices and running-query controls take
  priority over the cue.
- Named prompts such as Save, Rename and Jump to line keep a usable field
  at 40x8 and show the active confirmation key. Prefer a bound Dismiss key
  for the Cancel hint, or the bound Cancel key when it is the available
  route. Long configured keys can use separate borders.
- A submitted invalid Save name keeps the original input in the field and
  shows a correction hint beside the active controls at 40x8. The library's
  existing saved-query name rules determine the hint. Validation precedes
  any write request. Edit the value and confirm again, or cancel from the
  same prompt. A changed editor source asks for a fresh Save.
- Create a file exclusively when the typed name is absent, including when
  saving under a new name from an associated tab. A direct update to an
  associated query requires the same resolved path and raw version previously
  opened or saved. An occupied different or changed destination opens a review
  showing its full filename. Edit name is the default and preserves the typed
  name. Close cancels. Replace commits the exact reviewed file version and the
  reviewed editor draft. Save and Replace require a usable viewport and a
  confirmation after any resize first observed by the activation. The Save
  prompt offers the same confirm and cancel actions through keyboard and mouse.
  Paste leaves the confirmation selection intact. If redaction hides any part
  of the filename, offer Edit name and Close.
- The compact Save terminal journey observes the completed wide viewport
  after restoring its size, then checks clean Ctrl+Q and terminal restoration.
  The ConPTY journey observes the loopback target's offline diagnostic
  before edits and the Help results after explicit local execution.
- If reviewed replacement fails, restore the previous name only when it is
  free. Preserve competitors and report the retained path when restoration is
  unavailable. Replacement can briefly leave the original path vacant. An
  interrupted save can leave a `.previous` sibling. Windows read-only files
  keep their bytes and attributes. CLI inspection and removal use their
  existing file formats and name rules.
- **Remove saved query** searches the same library. The review names the
  selected file within its collection and defaults to keeping it. Explicit
  acceptance after the full filename fits moves it to a sibling ending in
  `.removed`, which can be renamed back. A collision leaves both files
  available. Open editor copies remain usable.
- Wrap the saved-query target with the same rendered cell widths and escapes
  as the command removal review. When the saved-query review covers the
  footer at 40x8 or in a wide, short terminal, show the active Close key
  inside the border. A click on Close
  dismisses the review when mouse capture is on. Show the action key on the
  selected Keep or Move row. Keep stays available when the filename needs
  more room. Show Move only when the entire target is reviewable, and name
  the `.removed` destination when the filename uses the space for the note.
  Keep clipped workbench text out of the margins around the full-height review.
- Insert a snippet at the editor caret as one undoable change. Preserve the
  surrounding draft and the complete SQL body supplied by the library,
  including line endings. Insertion marks the current tab modified. Attempting
  to insert an empty snippet keeps the selection and shows a notice. Opening a
  snippet in a new tab at the tab limit also keeps the selection and explains
  how to proceed.
- The snippet library confirms removal by name and keeps a recoverable
  sibling. The review requires room for the full filename and uses the same
  rendered cell widths as the saved-query review. Capturing
  the editor uses an unused snippet name, preserves the SQL byte for byte
  and reports the actual storage outcome. The configured directory controls
  both operations.
- Both removal reviews identify the raw file version that supplied the
  listing. A changed version keeps its original name and directs the user to
  reopen the library. A readable saved query with invalid UTF-8 remains
  recoverable. If the file cannot be verified after the move, restore it
  when the original path is vacant and otherwise show both paths.
- When redaction hides part of a saved-query or snippet filename, the
  picker can still select its entry. The removal review explains that the
  name is hidden and offers Keep only. No input can move that file from the
  review.

## QA acceptance

- Run Statement on a trailing watch directive watches the preceding SQL
  statement with its original source position. Verify inline and newline
  directives, an earlier query in results, a batch, malformed directives,
  and the second watch iteration.
- A PROD watch whose SQL needs production confirmation reports the reason
  before prompting or sending SQL. Exercise companion and standalone
  syntax, mixed batches, the existing timer and ordinary one-time Run.
- In a CRLF draft, End stops at the visible line end. Left and Right cross
  the pair in one keypress. Backspace and Delete join lines by removing the
  whole pair. Line comments preserve it. The editor displays the line body,
  uses the same body for pointer placement, and keeps a lone CR as text.
  Enter and Duplicate line use the current separator or the preceding
  separator on an unterminated line. Use LF when neither exists and CRLF
  when the new break immediately follows a literal CR. Undo restores the
  exact bytes and caret.
- Move SQL lines up or down without changing the original LF and CRLF
  separators. Keep each separator between the same line positions, including
  in a mixed-ending script. Move the caret with its text and restore the
  exact previous draft and caret with one Undo. An empty final line can
  participate in a swap. If a move would join a literal CR to an LF-only
  separator, explain the conflict and keep the draft and caret in place.
- Insert an activated catalogue name at the caret as one undoable edit.
  Apply the same literal insertion to quick SQL and palette choices so CR
  and CRLF inside a quoted identifier survive as part of the name.
- Stage an INSERT template with placeholders only for loaded columns that
  accept explicit values. When all known columns require a generated value,
  stage `DEFAULT VALUES`. The editor waits for the separate Run action.
- When a table needs more values than the named-parameter prompt accepts,
  show the actual count and limit before staging. Keep the compact palette
  searchable and leave the draft, caret and Undo history in place.
- In Save and psql argument fields, move by grapheme with Left and Right,
  reach the ends with Home and End, and delete on either side of the caret.
  Typing into the initially selected argument can still replace the value in
  one step. A click in the field places the caret on the painted text without
  applying the argument or saving the file. The compact viewport keeps the
  caret visible and masks redacted text across the full field.
- Exercise the editor and saved-query journeys through normal TUI input,
  including cancellation, undo, keyboard and mouse, compact ASCII and colour
  degradation, and clean exit. Run workbench viewport and resource tests.
- In the redacted-filename terminal journey, observe the complete review
  before resizing. Attempt Move and dismiss the snippet review at the
  painted compact size. Check the original bytes and recovery paths there.
- Check the small-terminal warning and restored argument field through an
  owned PTY. Verify input suspension and defer the first Apply that detects
  a resize at the runtime boundary with controlled backend dimensions.
- On pull requests and main pushes, drive guided command editing in the
  Windows CI build through an owned ConPTY. From a synthetic help directive,
  stage the help command by its intent, verify the new scratch destination and
  the absence of execution during editing, and exercise Keep, Remove and
  Undo. Apply and undo a display argument in another scratch tab. Repair
  and undo an invalid display argument in a separate scratch tab. The
  separate Run of help produces its tabular result. Observe normal Ctrl+Q
  exit before closing the pseudoconsole and verify the original fixture bytes.
- Exercise repeated editor and command-palette frames with a large SQL
  draft. Preserve delimiter and statement markings across quoted or
  commented regions, and compare model-to-frame rendering timings.
- Test interrupted PostgreSQL execution on disposable sessions. A server
  FATAL or PANIC response during a statement carries the connection-loss
  outcome and unknown transaction state. Keep delivered SQLSTATE and completed
  preceding results. At 40x8, keep the lost connection, unknown statement
  outcome and unknown transaction state visible for an interrupted query.
  The completed prefix is available through the ordinary Results view and
  the diagnostic details retain any delivered SQLSTATE. An interrupted
  retained-result refresh keeps its previous snapshot and reports the unknown
  outcome without retrying. A local oversized-cell refusal advises verifying
  write effects before attempting another execution.
- Run the interrupted-batch terminal journey in the Linux PostgreSQL
  Unix-socket CI job. Start execution at 40x8 and end the verified test
  backend while statement two waits. Check all three compact status messages,
  the first statement's computed value in Results and SQLSTATE `57P01`
  in expanded diagnostics. Ctrl+Q restores the terminal and leaves the
  fixture file intact.
- At 40x8, show a retained value under the column names where there is room
  after the retention warning and active notice. Defer optional grid spacing
  and metadata before losing the data row. Use the visible rows for keyboard
  paging, mouse hit targets and scrollbar placement.
- At 40x8, keep the caret position and an entire unsaved marker in the editor
  title. Use `unsaved` when space rules out `[modified]` and abbreviate unusually
  long coordinates when needed. Give optional title information the remaining
  space. Preserve the editor text rows and the priority of a visible crash
  recovery warning.
