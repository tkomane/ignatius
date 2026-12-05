# Feature Specification: Session State Persistence and Automatic Crash Recovery (043)

## 1. Context and Problem Statement
When database administrators, data engineers, and developers write ad-hoc SQL, craft schema migrations, or analyze incident forensics in a terminal workbench, unexpected interruptions can occur:
- Terminal emulator crashes, PTY disconnects, network drops (SSH), or battery exhaustion.
- OS signals (`SIGKILL`, `SIGTERM`, system restart, kernel panic).
- Accidental terminal window closures while multiple editor tabs contain unsaved scratchpad queries.

Without persistent session state and automatic crash recovery, critical queries, uncommitted transaction templates, and multi-tab scratchpads are lost permanently, forcing operators to rebuild queries from memory or scour shell histories.

Feature 043 delivers automated, atomic session state persistence and crash recovery, completing **Milestone 9: Multi-Buffer Editor & Scratchpad Persistence**.

## 2. User Scenarios & Capabilities

### Scenario 1: Automatic Recovery Detection on Startup
An operator had 3 open editor tabs with unsaved schema migration drafts when their SSH session dropped. Upon reconnecting and launching `ignatius`:
- Ignatius detects an unrecovered session journal in `<data_dir>/recovery/session_journal.json`.
- A prominent Dieter Rams Field Industrial hardware capsule appears:
  `[CRASH RECOVERY: 3 UNSAVED BUFFERS DETECTED] [Ctrl+K r] Restore  [Ctrl+K d] Discard`
- Pressing `Ctrl+K r` immediately restores all 3 tabs with their respective titles, file path associations, cursor positions, dirty markers, and split layout.

Recovery restores the active tab by its original journal position. Empty
scratch tabs are omitted and file-backed tabs are retained. If the active
tab was omitted, select the first retained tab after it, or the last retained
tab when none follows. An out-of-range active position also selects the last
retained tab. If no tab can be restored, keep the current workspace.

For a split workspace, recovery keeps the saved secondary tab when it
survives filtering and differs from the active tab. For older journals
or an unavailable secondary tab, use the next retained tab in tab order,
wrapping at the end. A split with one surviving tab becomes unsplit.
Accepting recovery keeps the previous journal until an atomic checkpoint
replaces it. A refused checkpoint leaves that copy available.

An empty or whitespace-only file-backed tab is an editor draft. Recovery
retains its exact text, file association and modified marker. Opening and
restoring the draft leaves the original file on disk, ready for the operator
to save through the ordinary editor action. If an operator clears a file
while the recovery decision is pending, accepting recovery preserves that
new draft beside the recovered tabs. Every preserved draft counts toward
the 16-tab limit. If the two sets cannot fit, keep the current workspace
and the unrecovered journal available for a later decision.

A recovered prefix keeps its missing-tail marker through ordinary edits,
formatting, saving and later checkpoints. Replacing the entire editor from
a complete source clears the marker. Undo and Redo restore the marker
associated with the corresponding editor text.

### Scenario 2: Headless Scriptable Recovery
An operator working in an automated terminal environment or headless server checks if any orphaned queries remain:
- `ignatius recovery status` prints a clear summary of unrecovered buffers, timestamps, and session ID.
- `ignatius recovery restore --format sql` outputs the recovered SQL statements directly to stdout.
- `ignatius recovery discard` deletes the journal while the recovery slot is idle.

The status includes file-backed drafts with blank text in its recoverable
buffer count. The SQL route emits nonblank SQL and reports an empty SQL
export on stderr. JSON restore retains the exact editor text and file
association for cleared drafts. Both formats leave the journal available.
Status counts recovered prefixes with missing tails. SQL restore names the
missing tail even after the prefix has been edited and checkpointed again.

### Scenario 3: Clean Exit Safety
When the operator exits normally via `q`, `Quit`, or `Ctrl+C`:
- The recovery journal is cleanly cleared or flagged with `clean_exit: true`.
- Subsequent launches start fresh without false crash alarms.

An external Unix `SIGTERM` restores the terminal and checkpoints the current
workspace as interrupted. The draft remains available through headless restore
and at the next interactive launch. A journal awaiting a recovery decision
stays byte-for-byte intact. The checkpoint respects the existing recovery
opt-out and leaves any previous journal intact if publication fails.

### Scenario 4: Workbenches sharing a data directory

Each data directory provides one recovery slot. The first enabled workbench
claims it before loading, cleaning or checkpointing the v1 journal and holds
the claim until exit. A competing workbench can edit SQL and warns the operator
to save its drafts. It starts with recovery off for that launch. A later
workbench can claim the slot after the owner exits or is interrupted. Separate
`IGNATIUS_DATA_DIR` values give workbenches independent recovery.

Headless status and restore read the latest committed checkpoint while a
workbench owns the slot. Headless discard requires the slot and reports exit
`3` while it is held. Interactive discard closes the pending decision only
after the runtime confirms removal. On failure, keep the decision open and
guard the journal against checkpoint or clean-exit replacement.

## 3. Non-Functional Requirements & Design Principles
- **Dieter Rams Field Industrial Design**: Hardware recovery capsule styled with `Token::Focus` (phosphor amber `#FBBF24`) and high-contrast labels.
- **Strict ASCII Rule**: No Unicode em dashes or en dashes in code, markdown, or stdout.
- **Atomic Journal Writes**: Recovery state is written to a temporary sibling file and atomically renamed to prevent corruption during power cuts or crashes mid-write.
- **Resource Bounds**: Recovery files are capped in size; individual buffer retention obeys system memory bounds.

### Crash and restart verification

The owned PTY journey confirms the painted editor and the dirty active draft
in the persisted journal before terminating the client. After restarting,
observe the recovery capsule and verify that quitting without a decision
preserves the same journal bytes.
