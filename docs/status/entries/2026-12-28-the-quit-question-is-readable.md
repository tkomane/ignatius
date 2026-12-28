# The quit question is readable in a light terminal - 28 December 2026

- **What was wrong**: the question that appears when you quit while a statement runs draws
  its box in the theme's dark surface. Three of its four lines had no text colour of their own,
  so a light terminal drew them black on dark. QA saw it in the published `0.1.0-rc.3`, in
  xterm and gnome-terminal.
- **What changed**: those lines in `src/ui/widgets/overlays.rs` use the theme's text colour.
- **Verification**: a test draws the overlays and fails on text without a colour on a painted
  surface. Full suite and QA: recorded in the pull request.
