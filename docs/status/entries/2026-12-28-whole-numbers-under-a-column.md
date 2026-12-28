# Whole numbers under a column - 28 December 2026

- **What was wrong**: in a narrow pane the summary under a column ended inside a number.
  `sum 5...` could be 5 or 5 million.
- **What changed**: values are left out from the end, each as a whole.
- **Space**: row numbers and errors have one cell at the left. A click still finds its row,
  because drawing and clicking share one function for the width.
- **Less work**: a sort prepares each key once, a filter on plain ASCII allocates nothing,
  and the object tree keeps its list of rows until something in it changes.
- **Verification**: unit tests beside each module. Full suite and QA: recorded in the pull
  request.
