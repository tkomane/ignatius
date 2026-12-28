# A public page about the pipeline - 28 December 2026

- **What was wanted**: the owner asked for the pipeline to be documented in the repository,
  "professional, slick, visual documentation for public consumption".
- **What was missing**: a newcomer found no page that shows the whole way, says what each
  check means or gives the commands to verify a download with their real values. The README
  did not lead to the release guide.
- **What changed**:
  - [How Ignatius is built, tested and released](../../operations/pipeline.md), with three
    pictures, each wide and narrow, light and dark. `scripts/render-pipeline.py` draws them,
    and its `--check` fails when a file differs from what it draws.
  - Links to it from the README, `CONTRIBUTING.md`, `SECURITY.md`, `release.md` and
    `verification.md`.
  - Corrected: the pre-push hook takes minutes and not seconds, and leaves some checks to
    CI. The practice database needs OpenSSL. The open checks of September in
    `verification.md` read as if they were of today, so the page now leads to
    [the status](../../status.md#not-done).
  - The PostgreSQL badge in the README has no elephant any more, because PostgreSQL's
    trademark policy asks that its logo is not changed.
- **Verification**: every sentence was compared with the workflow files. The provenance
  command ran on all three archives of `0.1.0-rc.2` and on one of `0.1.0-rc.1`, with GitHub
  CLI 2.89.0 on Linux, and refused a changed file and a wrong version. It took Sigstore's
  root file from its repository, because that machine could not reach the usual address.
- **Still open**: nobody ran the cosign command or the Windows block from the page itself.
  The answer shown for cosign is from the run that published `0.1.0-rc.2`. The check of a
  release by the new signing jobs waits for the next rehearsal.
