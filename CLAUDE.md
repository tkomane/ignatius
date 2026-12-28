# Working in this repository

Operational guidance only. The rules live in `.specify/memory/constitution.md`
and the current state lives in `docs/status.md`. Read both before changing
anything.

Ignatius is meant to be beautiful all the way down, from the screen to the build
folder. [The fire](.specify/memory/constitution.md#the-fire) says why, in eight lines
written to you. Read it first.

## Orient first

```bash
cat docs/status.md                                  # what is done, what is not
git log --oneline | head -20                        # recent work
git status                                          # uncommitted work is someone's
cat specs/001-foundation-vertical-slice/tasks.md    # task checkboxes are authoritative
```

Never assume the repository is empty or that a summary of it is current. Check.

## Plan and take an agent assignment

Read [the roadmap](docs/product/roadmap.md) for milestone order,
[the delivery plan](docs/product/agent-delivery-plan.md) for scoped work packages,
and [the agent playbook](docs/operations/agent-playbook.md) for ownership and
handoff. Use full feature slugs, including the two historical `007` directories.
The selected feature's spec/tasks remain authoritative; roadmap packages do not
replace their completion evidence or authorize public releases or destructive actions.

## Where authority lives

| Question | Authority |
| --- | --- |
| What may I not do? | `.specify/memory/constitution.md` |
| What are we building next? | `specs/<feature>/spec.md` and `tasks.md` |
| Why is it built this way? | `docs/architecture/decisions/` |
| What does this release actually support? | `docs/support/compatibility.md` |
| What is the state right now? | `docs/status.md` |
| What was done, and how was it checked? | `docs/status/entries/`, and `docs/status/archive/` for older entries |
| What is the product called? | `src/branding.rs`, nowhere else |
| What do the exit codes mean? | `src/exit_code.rs`, mirrored in the compatibility doc |

## Validating a change

```bash
cargo xtask db up      # disposable server with synthetic fixtures
cargo xtask verify     # every gate, collecting failures, with a summary
```

`verify` runs formatting, lints, unit tests, the CLI contract and the integration
tests, continuing past a failure so one run shows every problem. It exits
non-zero if any gate failed.

When a change alters what the terminal shows or does, also follow
`.claude/skills/verify/SKILL.md`. It opens the real workbench without a screen, presses
keys and saves what was shown.

Without a running database the integration tests skip and both xtask and the
tests say so. A skip is not a pass: report it as a skip.

Every checkout shares one pair of servers. When another worktree may be using
them, set `IGNATIUS_DEV_PORT` (for example 55442) for every xtask command,
`db down` included, to work on
[a pair of your own](docs/operations/local-development.md#servers-for-one-checkout).

Unit test modules live in a `tests.rs` file beside the module, never inline in a
production file, so CodeQL's test-path exclusion keeps the scanner reading
shipped code.

## Handling secrets

- Never put a real credential in source, configuration, a test fixture, a commit
  message, a log, or a shell command. The container credentials in `docker/` are
  synthetic and stay that way.
- Passwords live in `secrecy::SecretString`. Anything displayable goes through
  `diagnostics::redaction`. There is one redaction implementation; do not add a
  second.
- A new credential route needs a threat-model update in the same change.

## Recording status

- Give each dated entry a file of its own, `docs/status/entries/YYYY-MM-DD-short-title.md`,
  so that parallel pull requests do not collide.
- Change `docs/status.md` only when something on it stops being true. It is a page, not
  a log: a test fails when it reaches 200 lines or 16 KiB.
- Search the archive with `git grep`. Do not read it whole, and do not add to it.

## Preserving other people's work

- Inspect before writing. Never overwrite a file you have not read.
- When two changes conflict, keep both behaviours unless one is wrong. A merge
  being inconvenient is not a reason to discard a side.
- Commits are small, imperative, and explain why. Do not tag, sign, or publish
  public releases without owner authority.

## Getting a change merged

For every pull request:

1. A dedicated principal QA engineer, separate from the author, writes tests for
   it and commits them to the same pull request.
2. The QA engineer signs off the exact commit, or rejects it with a reproduction.
3. If the owner's GitHub account (`tkomane`) opened it, which includes the ones that
   you open for the owner, merge it once that sign-off stands and every check on the
   head commit is green. Do not ask the owner to review it.
4. If anyone else opened it, a bot such as Dependabot included, do not merge it and
   do not switch on auto-merge. It waits for the owner, also after a sign-off and
   green checks. Do not carry that change into a pull request of your own without
   asking the owner.

What the QA engineer does is in
[the agent playbook](docs/operations/agent-playbook.md#quality-assurance-on-every-pull-request).

## Reporting verification

Report these separately and never merge them:

- what a focused test proved
- what the full suite proved
- what live evidence proved, on which platform, against which server version
- what remains unverified

"The tests pass" is not evidence about the terminal. "It compiles for Windows" is
not evidence that it works on Windows. Say which one you have.
