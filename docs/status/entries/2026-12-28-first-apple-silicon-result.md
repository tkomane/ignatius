# The owner's Mac reports its first result - 28 December 2026

- **What happened**: after the fix of #490 the schedule on the owner's Mac tested commit
  `b784ee89` by itself: 4,356 tests passed, in 7 minutes. GitHub shows the green status
  `Tests on Apple silicon` on that commit.
- **What it took**: 31 GB on the external SSD, and about 4 GB more during the round.
- **Still open**: a round after the Mac slept, and one with the disk taken away. A failure on
  a real commit has not happened yet, so its issue is only tested against stand-ins.
- **Verification**: the status on the commit, and the log on the Mac.
