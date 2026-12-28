# Windows provider launch tasks (Feature 011)

- [x] T001 Add and review the account-free x64 Azure CLI MSI launch probe in
  the Windows platform job. Prove the exact bare-name outcome and the
  packaged interpreter result on the hosted runner. Record image,
  architecture, installed version and run evidence. [Plan](plan.md)

On 25 November 2026, commit `620e6e2c1384d4980b1eba151a84b935a358c5b8`
ran on Windows Server 2025 x64, image `windows-2025-vs2026` version
`20261116.315.1`, OS build `10.0.26100.0`. Azure CLI MSI `2.93.0` returned
`missing-program` for bare `az` on the MSI path and `version-matched` for its
packaged interpreter. [Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45691294548/job/139477135355)

- [x] T002 Give the Windows x64 built-in Entra provider the verified MSI
  launch route. Prove native precedence, pre-start-only fallback, intact
  configured overrides, TLS and the shared deadline and credential handling.
  Verify the automatic route through the opt-in Windows version probe.

On 25 November 2026, commit `fc221a297d41b0edcfddf823f7036d3fe6f6c33b`
ran on Windows Server 2025 x64, image `windows-2025-vs2026` version
`20261116.315.1`, OS build `10.0.26100.0`. For Azure CLI MSI `2.93.0`, bare
`az` reported `missing-program`, the direct package control reported
`version-matched` and the production built-in resolver reported
`resolved-entra=version-matched`. The Windows junction and zero-timeout
configured-provider tests passed. [Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45695897697/job/139493085072)

- [x] T003 Verify the built-in direct AWS CLI launch on hosted Windows x64
  against the installed MSI version using an account-free version probe.
  Record the runner identity, source and observed launch result.

The opt-in CI dispatch at `732a882` passed on Windows Server 2025 x64
(`windows-2025-vs2026`, image `20261116.315.1`, OS build `10.0.26100.0`).
The built-in direct launch of `aws.exe --version` reported AWS CLI v2
`2.40.3`, matching the registered MSI `2.40.3.0`. The fixed-argument probe
used a synthetic TLS-required target and a fresh account-free worker.
Live RDS or Aurora IAM authentication requires its own controlled test.
[Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45705066295/job/139524815561)

- [x] T004 Verify the built-in direct Google Cloud CLI route and the packaged
  Windows launcher with an account-free version check on the same verified
  archive. Record the exact source, archive and runner identity.

On 26 November 2026, the opt-in dispatch at `0ec9ce1` passed on Windows
Server 2025 x64 (`windows-2025-vs2026`, image `20261123.321.1`,
OS build `10.0.26100.0`). It matched the bundled-Python archive `594.0.1`
to SHA-256
`9612ee5a32a13e917fda84a0dce8028264c3fec1e8ca2738d1d43c312c675332`.
The stock direct route returned `missing-program` and the packaged
`gcloud.cmd` version control returned `version-matched`. The full hosted
CI run passed. A supported direct route and live Cloud SQL IAM remain open.
[Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45711578601/job/139549559128)

- [x] T005 Verify the checksum-pinned Windows archive's bundled interpreter
  with a shell-free version-only control. Bind the result to the archive,
  exact source, runner and existing account-free worker.

On 26 November 2026, the exact dispatch at `ac53497` passed all 17 CI jobs.
The verified `594.0.1` bundled interpreter and Python entrypoint returned
`bundled-python=version-matched` on Windows Server 2025 x64
(`windows-2025-vs2026`, image `20261116.315.1`, OS build `10.0.26100.0`).
The receipt also recorded `bare-gcp=missing-program` and
`wrapper=version-matched`. Trusted package discovery and a supportable
startup contract remain prerequisites for an automatic provider route.
[Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45716059236/job/139562288603)

- [x] T006 Apply the shared provider output and retention limits (FR-1110).
  Prove complete-stream handling, overflow, draining and diagnostic
  precedence. Verify the provider mechanism on disposable TLS PostgreSQL
  and the Windows x64 MSI launch with the existing version-only probe.

[Focused, TLS and Windows evidence](../../docs/status/archive/2026-11.md#wave-88---bound-cloud-provider-output-capture---26-november-2026)

- [x] T007 Give the built-in `gcp` provider the package launch route on Windows
  (FR-1111). Prove native precedence, pre-start-only fallback, intact configured
  overrides and the messages for a missing package and a missing interpreter.
  Run the whole built-in command on the pinned archive without an account.

On 28 December 2026, the opt-in dispatch at `b3dd630` passed on Windows Server
2025 x64 (image `20261213.340.1`, OS build `10.0.26100.0`) with archive `594.0.1`,
matched to the SHA-256 above. It recorded `bare-gcp=missing-program`,
`resolved-gcp=token-read` for the unchanged built-in command with a synthetic
token, and `client=refused-by-gcloud` for `ignatius.exe` with nobody signed in.
Live Cloud SQL IAM remains open.
[Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/52235549425/job/161532925229)
