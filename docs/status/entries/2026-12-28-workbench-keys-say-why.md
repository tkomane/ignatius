# A workbench key that does nothing says why - 28 December 2026

- **What was wrong**: `Ctrl+K d`, `y`, `n` and `:` did nothing and said nothing when their prerequisite was missing. At 80x24 the `Ctrl+K` guide drew 22 of its 59 keys and did not say that there were more.
- **Reproduced** on `466f7b7` in tmux at 80x24 with PostgreSQL 18: the screen after each of the four keys was the screen before it.
- **How far it went**: pressing every key after `Ctrl+K` in each state that can refuse one (not connected, empty editor, query or `COMMIT` running, query plan or error in the Results pane, failed transaction, an `EXPLAIN` in the editor, history off, focus elsewhere, another screen open) found more than 40 silent keys, not four. The keys that run SQL were silent too. The notice of `Ctrl+K m` was stored and never drawn.
- **What changed**:
  - `refuse` in `src/app/update.rs` puts the prerequisite in the footer. It takes the words from `action_prerequisite` in `src/app/discovery.rs`, which the command palette already showed. A few of those words are now an instruction instead of a noun.
  - `chord_guide_rows` in `src/ui/widgets/overlays.rs` says how the guide divides its keys over the terminal. Drawing and scrolling both use it. The guide names its rows on the lower border and scrolls with the keys that scroll help.
  - `Ctrl+K v` says that recording paused or resumed, because the header has no room for its mark at 80 columns.
  - Commands on the result grid are refused while a plan, an error, a failed transaction or the layout hides it. Before, some changed the grid unseen.
  - A screen that keeps a key for itself says to close it first. `\x`, `\timing` and `\watch stop` say what they did.
  - The newest words win the footer. A format or paste result used to stay in front of every later reason until the text was edited.
  - A column at its narrowest or widest says so. Width keys beside expanded rows ask for the table first.
  - A notice that belongs above the result grid goes to the footer when the Results pane does not draw it. `shows_notice` in `src/ui/widgets/results.rs` decides, from the same function that draws it. A command without rows now shows a copy notice in the pane.
  - `say_new_answers` in `src/app/update.rs` does the same for an answer that arrives later, such as the refusal or the outcome of a cell update.
  - The pane size keys say when the sidebar or the editor is as large or as small as it gets.
- **Found by QA** in six rounds: states that the first version missed (a plan, an error, a running `COMMIT`, an open screen, a zoomed pane), and wrong reasons while a plan loads, while a `COMMIT` or `ROLLBACK` runs after a key that did leave an open screen, and for a copy over a failed transaction.
- **Kept as it was**: a second key that is not in the guide still only closes it. A key that edits or moves, pressed where there is nothing to edit, still does nothing.
- **Known limits**: in a terminal of about 42 columns the footer cuts the words at their end.
- **Verification**: `no_chord_leaves_the_screen_as_it_was` in `src/ui/layout/tests.rs` and `tests/qa_silent_keys_contract.rs` press every key in the states above and compare the screens, so a key that is added later is covered. Full suite, screens and QA: recorded in the pull request.
