# Runtime state

Reconciled on **2026-09-04**. This describes the current execution model and
the identity invariants agents must preserve while integrating Features 012-024.

## The loop

```text
key press, resize, signal, or async completion
        -> Message
        -> update(&mut Model, Message) -> Vec<Effect>      (pure)
        -> executor performs each Effect                    (async, off the render path)
        -> new Messages
        -> render(&Model) -> frame                          (pure)
```

Input is read on its own thread and database work runs on the async runtime, so
neither can block drawing. The reducer is the only place state changes.

## Query lifecycle

```mermaid
stateDiagram-v2
    [*] --> Idle
    %% Assumption: one foreground execution at a time in an interactive session.
    %% Open evidence: combined switch, parameter, plan, update and refresh interleavings (W02).
    Idle --> Running: RunBuffer or RunStatement<br/>(only when connected and not busy)
    Running --> CancellationRequested: Cancel
    CancellationRequested --> CancellationRequested: Cancel again<br/>(no second request sent)
    Running --> Idle: ExecutionFinished(matching job)
    CancellationRequested --> Idle: ExecutionFinished(matching job)
    Running --> Running: ExecutionFinished(stale job)<br/>discarded
    note right of CancellationRequested
        Wording is "Cancellation requested".
        Only the server's answer produces
        "Query cancelled by server".
    end note
```

Every job carries an identity. A result whose identity is not the one in flight is
discarded, so a slow query finishing after a newer one cannot overwrite the newer
result. This is asserted by test, not by timing.

## Connection lifecycle

```mermaid
stateDiagram-v2
    [*] --> Disconnected
    %% Trust boundary: connection facts are read from the selected PostgreSQL server.
    %% Open evidence: native cloud launcher and provider-account behaviour (W06).
    Disconnected --> Connecting: startup
    Connecting --> Connected: session facts read back from the server
    Connecting --> Failed: diagnostic shown, exit code mapped
    Connected --> Lost: connection dropped
    Connected --> Connecting: explicit profile choice from eligible quiet state
    Lost --> [*]: no automatic reconnection in this release
    note right of Lost
        A statement in flight when this
        happens reports "Connection lost -
        query outcome unknown". Nothing
        is retried or replayed.
    end note
```

`Connected` is only entered after the server has answered questions about itself:
version, backend pid, search path, read-only posture and transport state. Those
facts come from the server, not from what was requested.

An explicit quiet-session profile choice re-enters connecting. The runtime
increments a connection generation and discards late work from the old target.
It clears old server facts, results, catalogue and pending prompts while keeping
the editor and documented local reading preferences. It does not reconnect on
loss automatically. `Reconnect` in the effect enum is the explicit password-
prompt retry during authentication, not authorization to replay a query.

Asynchronous profile-resolution failures and the initial catalogue-reload
intent carry the same connection-generation envelope as server completions.
The reducer rejects stale envelopes even when they were queued before a switch.
Installing the target used by a reconnect also rechecks generation while
holding its write lock: a check made before awaiting that lock is insufficient.

## Identity and confirmation boundaries

| Identity | Protects | Agent rule |
| --- | --- | --- |
| Connection generation in the runtime | Connection and metadata completions after a profile switch | Check current generation before publishing old facts; W02 reviews combined interleavings |
| Query/plan job identity | Foreground completions and cancel intent | Accept only the matching operation; keep ordinary results and plan state separate |
| Metadata request and object path | Tree definitions, dependencies and catalogue refresh | Reject superseded responses and expose loading/stale/unavailable states |
| Retained source job, row and column | Grid selection, copy and generated UPDATE | Use original positions, not sorted/filtered view indexes; revalidate at confirmation |
| Template and parameter bindings | Prompted query, reviewed write and explicit refresh | Keep values secret-bound and ephemeral; history retains the template, refresh prompts again |

The current implementation distributes those checks between the reducer and
runtime. This table states the contract to verify, not evidence that every
possible interleaving has already passed a runtime test.

Local view actions produce no execution effect. Plain EXPLAIN requests an
estimate; ANALYZE executes the statement after explicit confirmation and does
not imply rollback. A cell UPDATE has separate metadata, replacement and
exact-bound-review stages; only final confirmation sends one write. The prior
result remains a snapshot. A refresh explicitly reruns the eligible retained
source once, ignores later editor edits and re-prompts for parameters.

An admitted query can complete, fail, be cancelled by the server, or have an
unknown outcome after connection loss. `Cancellation requested` and delivery
of a cancel packet leave the outcome pending. A workbench query still waiting
for the shared SQL gate can be withdrawn locally before submission. The prior
transaction and result remain visible. Never infer a commit, rollback,
affected row or fresh result from losing the transport.

### The object tree's connection

Once the session is up, a second connection is opened for the object tree. It is
made from the same resolved target - the same host, the same credential route,
the same TLS outcome - moved rather than derived again, so there is no way for
the two to disagree about how they reached the server.

Two things differ, on purpose, and both are visible in `pg_stat_activity`:

| Difference | Why |
| --- | --- |
| `application_name` gains ` (objects)` | So someone reading the server's activity can tell the tree from the query |
| The session is read-only | Reading the catalogue is all it ever does, and the server is what enforces that rather than a guess here |

If the second connection cannot open, the workbench header shows `[objects:
shared connection]`. Object refreshes, expansion, definitions and dependencies
use the shared backend only when the user SQL gate is available and the
backend confirms idle status through `ReadyForQuery`. The gate covers the
status check and the entire read. A deferral leaves the previous tree and
completion snapshot available. Reload or retry the node when the query
connection is idle. The dedicated connection can refresh during a transaction
on the query connection. History status occupies a separate part of the header.

When the second connection alone ends, the client opens a new one within a second and leaves
the tree as it is. Until that is there, the tree and the screens read on the query
connection. If the new one is refused, for example because the password was typed and so is
not kept, or ends again within a minute, they stay on the query connection and the header
says so.

`ignatius connect --check` states that the interactive client opens this second
connection, since a second connection is a real cost on a constrained server.

Unqualified column completion observes effective schema order on the query
backend after it returns to idle. The observation belongs to the same
connection, catalogue and SQL revision. If a user statement supersedes it,
qualified suggestions can continue to use the catalogue while the workbench
waits for fresh evidence. The session details show the declared path returned
by that observation.

## Terminal lifecycle

Acquisition happens once, guarded by RAII, after a panic hook is installed.
Restoration is attempted on every supported exit path and is idempotent, so an
explicit restore followed by a drop is safe. Modes are undone in reverse order,
with the alternate screen left last. One atomic held/options mask lets the
panic hook recover the acquired mouse, paste and screen options without locking
during unwinding. It attempts all output cleanup and raw-mode cleanup before
the previous hook prints, and reports incomplete restoration truthfully.

## What is deliberately absent

- No global application model. The model is owned by the loop.
- No automatic reconnection. It would risk misrepresenting a transaction.
- No implicit re-execution, anywhere, for any reason.
- No timing-dependent state transitions, which is why the reducer takes no clock.
