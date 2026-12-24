# Local-first privacy

Part of the [README](../../README.md). What Ignatius stores, what it never sends, and how recovery works.

- **Zero third-party network calls.** No telemetry, no update pings, no accounts, and no sync. Ignatius connects only to the PostgreSQL servers you specify.
- **Result rows stay ephemeral** unless you explicitly export them.
- **History logs only SQL text, never result data**, and omits statements containing password-like tokens. Pause recording anytime with `Ctrl+K v`, skip a session with `--no-history`, or disable it with `history.enabled = false`.
- **Unsaved buffers survive crashes** in a bounded recovery journal (disabled when `--no-history` or `history.enabled = false` is set; pausing with `Ctrl+K v` leaves recovery active). Inspect, export, or discard journals from the CLI:

```bash
ignatius recovery status
ignatius recovery restore --format sql > recovered.sql
ignatius recovery discard
```

In the workbench, `Ctrl+K r` restores the active draft and omits empty scratch
tabs. If the active scratch tab was omitted, recovery selects the next retained
tab or falls back to the last retained tab. Clearing a file-backed tab is a
recoverable edit. `ignatius recovery restore --format json` preserves its
exact text and file association. If you clear a file-backed draft while a
recovery decision is pending, the restored workspace keeps the draft beside
the recovered tabs. If they exceed 16 tabs together, both the current
workspace and the journal stay available.

Each data directory has one recovery slot. The first workbench to claim it
keeps it until exit. Another workbench using that directory stays editable
and warns you to save its drafts. Set a different `IGNATIUS_DATA_DIR` when
opening a workbench that needs its own recovery. The CLI can inspect and export
the latest checkpoint. Close the workbench using the slot before running
`ignatius recovery discard`.

If recovery retained only the beginning of a draft, the capsule, recovery
status and SQL export identify the missing tail. The warning stays with
the recovered draft through later edits and checkpoints.

On Unix, an external `SIGTERM`, `SIGINT` or `SIGHUP` closes the workbench and keeps interrupted
drafts available for recovery. Deliberate Quit records a clean exit after any
earlier recovery decision has been resolved.

Paths, file permissions, and retention lifetimes are documented in [data handling](../security/data-handling.md).
