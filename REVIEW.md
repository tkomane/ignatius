# Review instructions

Failure in this repository means that Ignatius shows something untrue about a database,
or changes data that the user did not agree to change. Both are always Important.

## Faults that keep coming back

Each of these was fixed in more than one place between 21 and 27 December 2026. When a
change touches one, look for the same fault in the neighbouring commands and screens, and
report every place, not the first.

| Look for | Fixed before in |
| --- | --- |
| Text from the server (value, name, error, notice) shown without escaping | #425 #439 #441 #442 #464 |
| An answer that is cut, partial or out of date but reads as complete | #445 #448 #451 #464 |
| A production check that is missing or wrong on a command that can write | #414 #436 #449 |
| A session setting left behind on a connection pooler's shared session | #438 #444 |
| A routine matched by its text instead of the catalogue: overloads, arguments | #416 #421 #422 #430 |
| A quoted, mixed-case or keyword name split or matched wrongly | #401 #402 #406 #464 |
| The connect timeout, or any 30-second limit, applied to a running statement | #413 #431 #435 |
| A key or notice that does not fit at 80x24, with nothing to say so | #424 #429 #446 |

## Evidence

- A claim about behaviour needs a file and a line, or a command and its output.
- A test of a fix must fail without the fix. Say whether you checked.
- A change to what the terminal shows needs a saved screen from
  `.claude/skills/verify/`. "The tests pass" is not that evidence.
- A skipped integration test is a skip. Say which server version really ran.
- A new credential route, network call or file format needs its threat-model change in the
  same pull request.

## What to leave alone

- Anything that `cargo xtask verify`, `cargo xtask security` or CI already checks.
- `Cargo.lock`, `vendor/`, `THIRD_PARTY_LICENSES.txt` and `docs/status/archive/`.
- Naming and style are a nit. Report five at most.

A review does not merge anything. The merge rule is in `AGENTS.md`.
