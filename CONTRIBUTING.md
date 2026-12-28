# Contributing

## Before you write code

Read `.specify/memory/constitution.md`. It is short and it is binding. Then read
`docs/status.md` for where the work actually is, and the relevant
`specs/<feature>/spec.md` for what is being built.

Behaviour changes start with a specification, not a pull request. If what you
want is not in a spec, propose the spec change first; it is a cheaper
conversation.

## Getting set up

See `docs/operations/local-development.md`. In short: a Rust toolchain, Docker
for the disposable PostgreSQL server, and:

```bash
cargo xtask db up          # disposable PostgreSQL with synthetic fixtures
cargo xtask verify         # every gate, with a summary
cargo xtask install-hooks  # run those gates before every push
```

Working in several git worktrees at once? Set `IGNATIUS_DEV_PORT` so that each has
its own servers, as `docs/operations/local-development.md` describes.

Main is protected: changes arrive as a pull request, and its required CI checks
must pass before it can merge. The pre-push hook runs formatting, lints,
documentation and the tests on your machine first. That takes minutes, and leaves out
Rust 1.90, the dependency check, CodeQL and the other systems, which only CI has.
[What each check tells you](docs/operations/pipeline.md#what-happens-to-a-change), also
for a pull request from a fork.

Every pull request also gets tests from a dedicated principal QA engineer, who did
not write the change. They are added to your pull request. The owner then decides
whether to merge it. Only the owner's own pull requests are merged without that
decision, once the QA engineer has signed them off and every check is green.

## What a good change looks like

- One coherent thing per commit, with an imperative message that explains why
  rather than restating the diff.
- Tests beside the behaviour they prove. A test name should read as the claim it
  is making.
- Unit test modules in a `tests.rs` file beside the module, not inline in a
  production file: CodeQL excludes test paths from analysis, and the production
  file is what the scanner should read.
- Documentation and release notes updated in the same commit as the behaviour.
- A record of the work, when it needs one, in a file of its own in
  `docs/status/entries/`. [How](docs/status.md#where-a-new-entry-goes)
- Nothing that weakens a constitutional principle. If a principle is genuinely
  wrong, amend it explicitly rather than routing around it.

## What will be sent back

- A new dependency without a reason, or a second way to do something that already
  has one implementation. Redaction in particular has exactly one home.
- Colour or an icon as the only carrier of meaning.
- A status message that claims more than the code knows.
- A silent fallback: a retry, a downgrade, an ignored parameter, an implicit
  migration.
- A test that asserts a screenshot without asserting the meaning in it.
- An em dash in prose. Use a normal hyphen.

## Reporting results

Separate what a focused test proved, what the full suite proved, what live
evidence proved and on which platform, and what remains unverified. Skipped tests
are skips, not passes.
