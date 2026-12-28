# Quitting says what still runs on the server - 28 December 2026

- **What was wrong**: `Ctrl+Q` in the workbench while a statement ran left without a word, and the server went on. An `INSERT` with `pg_sleep(8)` was committed 9 seconds after quitting. Found on a Linux desktop with `0.1.0-rc.2`.
- **What changed**: the first quit stays while `Model::unfinished_work` in `src/app/model.rs` names something of the user's. A box says what runs, whether and how it can be cancelled, and that quitting again leaves while the server may still finish it. The second quit in a row leaves as before, without looking at the connection.
- **One place**: `apply_action` in `src/app/update.rs` asks, before any screen handles the quit, so every open screen, the `Ctrl+K` guide and the command palette behave alike. The palette stays open on Quit, so that `Enter` answers.
- **While the question shows**, `Ctrl+C` cancels the statement even where the screen underneath keeps that key for itself, because the question says so.
- **How to stay**: the box names `Esc`, which closes only the box. A click closes it too, and reaches nothing that it covers.
- **Two quits in a row leave** also when the work ended in between and a watched query started again.
- **What counts**: a statement or plan, a benchmark, a maintenance command, a routine request, an import, a transaction command, a page of the data browser, and an analyzed plan comparison whose screen is open. An export of the rows on screen is written before the next key is handled, so it never waits. Reads of the client for its own screens do not count.
- **Kept**: quitting with nothing running, `SIGTERM`, `SIGHUP` and the interrupt event on Windows leave as before.
- **Still open**: an import and a transaction command have no cancel, and the box says so. An analyzed plan comparison whose screen was closed is not known any more; it always rolls back. The same holds for a routine call with rollback. An unsaved draft is still dropped without a question. A held `Ctrl+Q` leaves, because a terminal sends it as many presses.
- **Checked**: reducer and frame tests in `src/app/update/tests.rs`, and by hand in a pseudo-terminal with PostgreSQL 18.7.
