# Apple silicon tests on the owner's Mac - 27 December 2026

- **What was wanted**: a result on Apple silicon for what is merged, without waiting for
  GitHub's scarce Macs and without false alarms. The tests of a change run on Intel.
- **What changed**: `scripts/mac-check/` lets a Mac of the owner fetch the newest commit of
  `main`, test it in a new virtual machine and report a commit status. `apple-silicon.yml`
  opens an issue on a failure and closes it on a later pass.
  [How it works and what protects the Mac](../../operations/mac-check.md)
- **Why not a GitHub runner on that Mac**: the repository is public, and a pull request
  could run code there.
- **Still open**: it is not installed. That needs the owner's yes, a token that the owner
  makes, and a first run on a real commit. Until then nothing reports
  `Tests on Apple silicon`, and a release still needs a run of `macos.yml` by hand.
- **Verification**: recorded in the pull request.
