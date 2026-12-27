# The Mac check can use an external disk - 27 December 2026

- **What was wanted**: the owner said yes to the check on the Mac, with its large files on the
  external SSD.
- **What changed**: `mac-check.sh install FOLDER` keeps the images and virtual machines in that
  folder. While its disk is not connected the check waits, as on a sleeping Mac, and never
  makes the folder on the internal disk. The disk has to be APFS, because each machine is a
  copy that shares its data with the image.
  [Set it up](../../operations/mac-check.md#set-it-up)
- **Still open**: the first run on the Mac.
- **Verification**: recorded in the pull request.
