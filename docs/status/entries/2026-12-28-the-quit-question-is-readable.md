# The quit question is readable in a light terminal - 28 December 2026

- **What was wrong**: the question that appears when you quit while a statement runs draws
  its box in the theme's dark surface. Three of its four lines had no text colour of their own,
  so a light terminal drew them black on dark. QA saw it in the published `0.1.0-rc.3`, in
  xterm and gnome-terminal.
- **What changed**: those lines in `src/ui/widgets/overlays.rs` use the theme's text colour.
- **Same fault elsewhere, found by the new test**: in a small terminal, `+2 more` beside the
  counts of a screen had lost its colour. Beside the box that asks for a name, and beside the
  review of a saved file that would be replaced, the terminal's own background showed through.
  Both are painted now.
- **Verification**: `tests/qa_sixteen_colours_contract.rs` draws the workbench, its questions,
  prompts and report screens in every theme, with 256 and with 16 million colours, in four
  sizes. It fails on text without a colour and on a background that is not painted. Full suite
  and QA: recorded in the pull request.
