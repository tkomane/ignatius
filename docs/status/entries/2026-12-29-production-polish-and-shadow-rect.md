# Polish, performance, shadow-rect, and showcase wave - 29 December 2026

- **Why**: around `0.1.0-rc.4` (`#529`, `c7b42572`), `#519`-`#526` landed before it and `#527`,
  `#530`-`#532`, and this follow-up branch landed after it, completing a focused pass of
  correctness fixes, rendering and completion optimizations, unified modal footer rails,
  regenerated showcase assets, and the last footer-hint cleanup so `main` is crisp heading into
  final `0.1.0` rehearsal and owner review.
- **Merged on `main` (`#519`-`#527`, `#530`-`#532`)**:
  - `#519` (`dfe903ff`): single-pass borrowed completion lexing and zero-alloc ASCII case folding.
  - `#520` (`c1874097`): normalized `DecimalKey` equality matching `Ord`, and display-width
    alignment for ASCII and psql table exports.
  - `#521` (`4d93e1be`): held SQL editor vertical and horizontal scroll on mouse clicks inside
    visible text.
  - `#522` (`0829ba91`): re-checked inheritance children inside the `Ctrl+K u` `UPDATE` query.
  - `#523` (`253197f4`): scrolled Routine Runner Arguments-tab notices with `RowWindow` and pinned
    the outcome divider above the counted rows.
  - `#524` (`ffd9f1ce`): composite foreign key support in `ignatius seed` with atomic parent
    tuple sampling and fallback literals for unfilled positions.
  - `#525` (`b61ffc63`): value-based `money`/`interval` sorting, stricter `browse --table` name
    checks, and Data Browser column sorting.
  - `#526` (`85ccc165`): zero-alloc `untrimmed_row_count`, padded error/setup keycap chips, and
    single-backslash `\format` docs.
  - `#527` (`14bf9899`): unified 17 modal footers onto `keycap_rows`, refined Server Activity
    row selection and metric wrapping, and cleared waiting prose behind the boot reveal.
  - `#530` (`ce1633c0`): regenerated 41 showcase screenshots, APNGs, and tour GIFs from
    `14bf9899`.
  - `#531` (`aa4a17f6`): replaced full-screen `Buffer::clone()` overlay shadow detection with
    `Option<Rect>` return values from overlay renderers.
  - `#532` (`1fbc85a7`): calmed the Definition footer rail, removed `/j/k` leakage from 6 modal
    footers, and aligned `src/app/discovery.rs` to `"Write defaults"`.
- **This follow-up polish branch**: replaces the last 5 standalone `"j/k"` footer hints in
  `src/ui/widgets/overlays.rs` (Logical Replication, Cluster Config, Data Browser, Plan Diff,
  Result Analytics) with `arrow_keys(presentation)` while keeping `j`/`k` input handling intact,
  and updates the 5 matching assertions in `src/app/update/tests.rs`.
- **How checked**:
  - Focused tests on this branch: `cargo --locked fmt --check`,
    `cargo --locked clippy --all-targets -- -D warnings`,
    `cargo --locked test --lib -- ui::widgets::overlays::tests:: app::update::tests::`, and
    `cargo --locked test --test documentation_matches_the_build`.
  - Full suite: not re-run on this branch; each merged PR `#519`-`#527` and `#530`-`#532`
    carried separate QA sign-off and required CI checks on GitHub.
  - Live evidence: none on this branch; regenerated showcase assets in `#530` were captured
    from `14bf9899`.
  - Unverified on this branch: full `cargo xtask verify`, live PostgreSQL integration tests,
    and real-terminal capture via `.claude/skills/verify/`.
- **Still waiting for the owner before `0.1.0`**: Apple silicon checks and workflow rehearsals
  plus signing/tag approval for `0.1.0-rc.4`; manual use in Warp, Windows Terminal, a Linux
  desktop, and plain mode with a screen reader; real Entra/AWS/Google Cloud sign-in records;
  `SECURITY.md` report-route test; trademark/domain decision; the rollback-enabled write-routine
  question; and final `0.1.0` approval (`docs/status.md` remains accurate and unchanged).
