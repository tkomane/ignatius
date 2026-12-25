## What changed, and why

<!-- Why over what. The diff already says what. -->

## Evidence

Report these separately. A skipped test is a skip, not a pass.

- [ ] `cargo xtask verify` passes locally
- [ ] Integration tests ran against a real server, rather than skipping
- [ ] Live evidence, if the change touches the terminal or the wire protocol:

<!-- platform, server version, what you observed -->

## Separate QA pass

Written by the principal QA engineer, not by the author. Without it, do not merge.
A pull request that the owner did not open also waits for the owner.

- [ ] Tests added by the QA engineer:
- [ ] Signed off at commit:

<!-- What was tried, defects found and fixed, what is unverified. -->

## Checks

- [ ] Documentation and `CHANGELOG.md` updated in this change, if behaviour changed
- [ ] `specs/` updated, if this completes or opens a task
- [ ] Dated entry in its own file in `docs/status/entries/`, and `docs/status.md` changed only if it is no longer true
- [ ] No new colour-only or icon-only meaning
- [ ] No secret in source, fixtures, logs or commit messages
- [ ] No silent fallback added: no retry, downgrade, ignored parameter or implicit migration
