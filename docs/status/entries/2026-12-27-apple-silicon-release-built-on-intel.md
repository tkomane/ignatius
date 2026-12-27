# The Apple silicon release is built on an Intel Mac - 27 December 2026

- **What was wrong**: a release needed four Apple silicon Macs from GitHub, and about one in
  three requests for one got none. GitHub reports that as a failure.
- **What changed**: `release.yml` makes the Apple silicon archive and its two repeat builds on
  `macos-26-intel`. Only the runtime check still asks for Apple silicon. The inventory
  records the kind of machine that built the program, and the runtime check now also reads
  which compiler made it, because an Intel Mac cannot start it.
  [How it works](../../operations/release.md#where-the-apple-silicon-archive-is-built)
- **What a trial showed first**: two Intel Macs rebuilt `0.1.0-rc.1` with the same bytes as
  each other. The published program, made on Apple silicon, has other bytes, because the names
  that Cargo gives to the crates differ.
  [Trial](https://github.com/tkomane/ignatius/actions/runs/52159575740)
- **Still open**: the runtime check can still wait for a Mac, or fail for want of one. Intel
  Macs at GitHub end in autumn 2027.
- **Verification**: recorded in the pull request.
