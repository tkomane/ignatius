# Releases are compiled without a shared cache, and signed apart from the code - 28 December 2026

- **What was wrong**: the jobs of `release.yml` that make the archives, repeat them and
  check them restored a build cache that other workflows share. So did `release-sign.yml`,
  whose only job held the signing identity and also ran the project's own tools. And a
  dispatch of `release.yml` could name another source than the ref it was started on.
- **What changed**: no release workflow uses a cache. `release.yml` builds the branch or tag
  it is started on. `release-sign.yml` has three jobs: one that can only read checks the
  candidate, one that can sign runs nothing of the project and refuses any file that the
  first did not check, and one that can only read checks the trust bundle.
  [Decision](../../architecture/decisions/0008-packaging-and-release.md#signing-apart-from-the-projects-code---28-december-2026)
- **What stays**: the signing identity, the names of the artifacts and the 23 published
  files. `release-publish.yml` is unchanged.
- **What it costs**: the three builds on Intel Macs take about 12 to 20 minutes longer,
  because they compile 196 crates and not 3. They run side by side. Linux and Windows
  take as long as before.
- **Corrected words**: the provenance names the signing workflow as the builder and says
  nothing about how the archives were compiled. The project claims no SLSA level.
- **Still open**: the new signing jobs have not run at GitHub. The next rehearsal on `main`
  is the first proof. It writes to a public log and needs the owner's yes.
- **Corrected the same day**: the tests that run the scripts of the signing jobs failed on
  the owner's Apple silicon Mac ([#506](https://github.com/tkomane/ignatius/issues/506)).
  They now run on Linux only, where those jobs run.
- **Verification**: recorded in the pull request.
