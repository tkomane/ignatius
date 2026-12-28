# A truthful footer and calmer reviews - 28 December 2026

- **What was wrong**: without a connection the footer still said `Ready | Autocommit`.
- **What changed**: it names the state of the connection. In a terminal of 50 columns or
  fewer it uses the short form while a notice waits, so that the notice stays readable.
- **Reviews**: prose breaks between words and has one cell of space at the sides from 20
  columns on. Keys are key caps.
- **Setup, tree, editor**: one wording for `Esc`; a quiet stripe on the selected row of a
  pane without focus, underlined where a terminal has no such colour; an error marker with
  space around it; `snapshot 09:41` instead of a cut sentence in the completion list.
- **Verification**: snapshot tests from 40 columns up, in every glyph and colour mode. The
  pictures in `docs/assets/` follow in a change of their own. Full suite and QA: recorded in
  the pull request.
