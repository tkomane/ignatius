# A click no longer scrolls the list under the pointer - 28 December 2026

- **What was wrong**: the first visible row of the results and the object tree was worked
  out from the selected row alone. After scrolling, the first click of a double-click
  selected a row in the middle, the list jumped so that this row was the last one, and the
  second click landed on another row. Nothing opened, and Copy would have acted on the
  wrong row. The result columns had the same fault after scrolling sideways. A test of
  `0.1.0-rc.2` in xterm, GNOME Terminal and Konsole found it.
- **What changed**: a click keeps the rows and columns that are on screen
  (`src/app/list_window.rs`). Drawing and clicking use the same calculation. Before each
  input the kept position is brought up to date, so a new result, a sort or a filter does
  not bring back an old one. Without a click the lists scroll as before.
- **Still open**: a click in the text of a scrolled SQL editor puts the caret on the right
  line, but the text still moves. No double-click acts there.
- **Verification**: tests click and double-click every visible row and column by screen
  position after scrolling, and a thousand mixed clicks, keys, wheel steps and resizes
  check that the selected row stays on screen. The first ones fail without the change. In
  xterm 390 and GNOME Terminal 3.52 under Xvfb, with PostgreSQL 18.7, a double-click
  before the change selected row 16 instead of 22 and row 14 instead of 21. After, it
  opened the value and the table under the pointer.
