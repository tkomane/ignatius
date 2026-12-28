# The name stays, and published files are locked - 28 December 2026

The owner decided both on 28 December 2026.

- **The name.** An unrelated tool, [noormdev/ignatius](https://github.com/noormdev/ignatius), has the same command and can install to the same folder. The README and the [install guide](../../operations/release.md#macos-and-linux) now say so and how to look. The [naming page](../../product/landscape.md#naming-gate) has what was found, and corrects the check of August, which missed it.
- **Locked releases.** GitHub's immutable releases are switched on, as [ADR-0008](../../architecture/decisions/0008-packaging-and-release.md) expects. The publish workflow already uploads to a draft and publishes last, which is the order that this needs. It has not published with the setting on yet. The two test versions that are out are not covered.
- **Still open:** a trademark search, a domain, and the four checks that the owner wants in the ruleset of `main`.
- **How it was checked:** GitHub's API answers `"enabled": true` for the setting. The other tool was looked at on its GitHub page and through GitHub's search, and not installed.
