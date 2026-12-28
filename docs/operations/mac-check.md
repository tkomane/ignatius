# Apple silicon tests on the owner's Mac

GitHub is short of Apple silicon Macs, so it tests every change on an Intel one
([why](verification.md#current-github-actions-coverage)). The published Mac program is for
Apple silicon. This check closes the gap: a Mac of the owner tests what was merged, and
reports it on the commit as `Tests on Apple silicon`.

**State on 28 December 2026:** at work on the owner's Mac Studio (M2 Max), with its machines on
an external SSD. The first result, for `b784ee89`, was 4,356 tests passed. The schedule
started that round by itself, and it took 7 minutes. Not seen yet: a round after the Mac
slept, and one with the disk taken away.

## How it works

1. Every ten minutes the Mac asks GitHub for the newest commit of `main`. GitHub never
   contacts the Mac, and no GitHub runner is installed.
2. If that commit has no answer yet, the Mac makes a new virtual machine from a fixed
   image, and that machine fetches the commit and runs the tests of `macos.yml`.
3. The machine is deleted, whatever happened.
4. The Mac sends one commit status with the result.

When several merges come close together, only the newest is tested. The ones before it stay
without a result.

## What it reports

| What happened | On GitHub |
| --- | --- |
| The tests passed | Green: how many tests passed |
| They failed, and passed in a second new machine | Green: "Passed at the second try", with the names of the first failures |
| They failed twice, each time in a new machine. Tests that run for more than two hours count as failed | Red, and an issue is opened |
| The Mac sleeps, is off or is offline | Nothing. It goes on when it is back |
| The disk with the virtual machines is not connected | Nothing. It goes on when the disk is back |
| The machine did not start, a download failed, or the disk is full | Nothing. It tries again, and after three times every six hours |
| GitHub refuses the token, for example because it expired | Nothing. The result is kept and sent later, one every ten minutes, and the Mac shows a notification |
| GitHub refuses one result for good (422), for example because it no longer knows the commit | Nothing. The Mac shows a notification with the result and goes on with the next one |

It is not a required check and must not become one: a sleeping Mac would then hold every
merge. No result means "not tested", never "passed". `mac-check.sh status` on the Mac says
what is waiting.

## When it fails

The commit is on `main` already. `apple-silicon.yml` opens the issue "The tests fail on
Apple silicon", or adds to the open one.

1. **No release** is tagged from a commit without a pass on Apple silicon
   ([steps](release.md#steps)). That is what keeps a late fault away from users.
2. Read `~/.ignatius-mac-check/logs/<commit>.log` on the Mac, or start `macos.yml` by hand,
   which runs the same tests on an Apple silicon Mac of GitHub when it has one.
3. The cause is in that commit or in one merged since the last pass. To narrow it down, run
   `~/.ignatius-mac-check/mac-check.sh check <commit>` for the ones between.
4. Fix it with a new pull request, or revert the commit that caused it. The issue closes by
   itself when a later commit passes.

## What protects the Mac

GitHub [advises against](https://docs.github.com/en/actions/reference/security/secure-use)
its own runners on a private machine for a public repository, because a pull request could
run code there. So this is not one.

- **Only `main`.** The machine refuses a commit that is not on `main`. Code from a pull
  request, forks included, is never tested here before it is merged.
- **A new virtual machine for each test.** It shares no folder and no clipboard with the
  Mac. Its network goes through Softnet, which lets it reach the internet but not the Mac
  or the home network.
- **The token never enters the machine.** It stays in the login keychain and goes to `curl`
  through a pipe.
- **A merge cannot change what runs on the Mac.** `install` copies the scripts, and only a
  new `install` replaces them. The tests come from the commit, but run inside the machine.
- **The words of a result are untrusted.** They are cut to 140 plain characters before they
  leave the Mac, and again before they go into an issue.

What remains:

- A merged change, or a crate that it brings in, can lie about its own result, because it
  runs where the tests run. The same is true on GitHub.
- An escape from the virtual machine would reach the Mac. That takes a fault in Apple's
  virtualisation.
- The token can set any commit status of this repository. The rules of `main` accept a
  status with the name of a required check from anyone who can set one, so a stolen token
  could make a check look green. It cannot merge, push or read anything private. Requiring
  those checks to come from GitHub Actions closes that, and is a setting for the owner.
- The image comes from Cirrus Labs, the makers of Tart, which OpenAI maintains since 2026.
  Its digest is fixed, so it cannot change unseen.

## Set it up

This changes the owner's Mac, so it needs the owner's yes. It takes a download of 27 GB and 31 GB
of disk. A test starts only with 30 GB more free, of which it uses about 5 GB. While it runs it
takes four processors and 8 GB of memory, at low priority.

1. Install [Tart](https://tart.run), which brings Softnet. Its
   [licence](https://github.com/openai/tart/blob/main/LICENSE) allows this use.

   ```bash
   brew install openai/tools/tart
   ```

2. Let Softnet open its network. This asks for the Mac's password, once per version: after
   `brew upgrade` brings a new Softnet, do it again, or no machine starts.

   ```bash
   softnet="$(readlink -f "$(command -v softnet)")"
   sudo chown root "$softnet" && sudo chmod u+s "$softnet"
   ```

3. On GitHub, make a [fine-grained token](https://github.com/settings/personal-access-tokens/new):
   only the repository `tkomane/ignatius`, only the permission "Commit statuses: Read and
   write", and an end date. Put it into the keychain. The command asks for it, so it does
   not show on the screen or stay in the shell history.

   ```bash
   security add-generic-password -U -a "$USER" -s com.github.tkomane.ignatius-mac-check -w
   ```

4. From a checkout of `main`, start it. This also updates it later.

   ```bash
   scripts/mac-check/mac-check.sh install
   ```

   To keep the large part on another disk, name a new folder on it. The disk has to be
   APFS. The scripts, answers and logs stay in `~/.ignatius-mac-check`.

   ```bash
   scripts/mac-check/mac-check.sh install /Volumes/DISK/ignatius-mac-check
   ```

   On a removable disk, macOS asks once whether "tart" may use it. Choose Allow: the round
   waits for the answer. Without it nothing is tested, and the Mac shows a notification.
   "bash" needs no access of its own, and must not get Full Disk Access.

The Mac's owner has to be signed in, because the keychain and the virtual machine need it. A
locked screen is fine.

## Take it away

```bash
~/.ignatius-mac-check/mac-check.sh uninstall
brew uninstall tart softnet
```

The first command deletes the schedule, the images, the logs and the token on this Mac.
Delete the token [on GitHub](https://github.com/settings/personal-access-tokens) too.
