# Every database test meets a server in CI - 28 December 2026

- **What was wrong**: the `PostgreSQL N` jobs named the tests to run by hand. 263 database tests in 54 files, and four in `src`, were not on that list. On a pull request they found no server, skipped and counted as passed. They ran against a server only before a release, on PostgreSQL 18.
- **What changed**:
  - The jobs run every database test on PostgreSQL 14, 15, 16, 17 and 18. They find the files by the variable that names the server, so there is no list left to forget.
  - `scripts/refuse-skipped-tests.sh` reads what the tests say and fails the job when one skipped. The skips that a job allows are printed.
  - The socket job runs both files with socket tests whole. A contract fails when another file asks for the socket.
  - The PostgreSQL images are pulled in three attempts, also before a release.
  - Tests that need xtask take the one that the job built. On macOS each `cargo xtask` writes the program anew, and on 28 December one test found it missing while another did that.
  - A job that hangs ends after 20 minutes for PostgreSQL and 12 for the socket.
  - The images for PostgreSQL 15 to 18 are the current official ones.
- **Found**: nothing in the product. Every test passes on every version. Five of the tests had never run in CI on a pull request or before a release, because they need a version before 18.
- **What it costs**: a PostgreSQL job takes minutes longer. The numbers are in the pull request. The macOS tests still take longer.
- **Tried first**: all 4,531 tests on every version. It found no more, and took 7 to 11 minutes instead of what is in the pull request.
- **Not covered**: one test each for `plpgsql_check`, PostGIS and pgvector. No CI job has those extensions.
