# The gates on main after three fixes - 29 December 2026

Checked on `c1d5b91e2d8393472ff539a3b0ba5f4299a86943`, which is `0.1.0-rc.4` and eight pull
requests more. This is the state of the code. It is not the release check of `008` T033,
which belongs to the commit that is to become `0.1.0`.

| Check | Where | Result |
| --- | --- | --- |
| `cargo --locked xtask verify` | Apple silicon Mac, PostgreSQL 18.7 plain and TLS | 4,871 passed, 0 failed |
| `cargo --locked xtask security` | the same Mac | what ran passed, `zizmor` without findings |
| `gitleaks` over the history of `main` | the same Mac, a fresh clone | no leaks in 699 commits |
| CI, macOS and CodeQL workflows | GitHub | passed: Linux, Windows, macOS and PostgreSQL 14 to 18 |

- **The database tests ran**, although the summary of `verify` says that they were skipped.
  `xtask` looks for the servers that the same checkout started, and these came from another
  one. Their addresses were given in `IGNATIUS_TEST_PG_URI` and `IGNATIUS_TEST_PG_TLS_URI`.
  The tests in `postgres_integration` took 6.28 s, and 0.01 s in a run without a server.
- **Skipped on the Mac**: the Unix socket and `cargo-deny`, which both ran in CI, and a real
  `plpgsql_check` server. `xtask security` skips `gitleaks` in a linked worktree, so the same
  pinned image ran by itself.
- **Not the pinned toolchain**: the Mac had Rust 1.101.0 from Homebrew and not 1.97.1.
- **Not shown by any of this**: use by hand in a real terminal, a screen reader, and a
  sign-in to a hosted cloud database.
