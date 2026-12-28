# The Mac check no longer reads the external disk itself - 28 December 2026

- **What was wrong**: installed on the owner's Mac on 28 December, the check tested nothing.
  In a schedule macOS decides for each program whether it may use a removable disk. It asked
  the owner about Tart, who allowed it, and refused `bash` without a question. The script
  read its marker file there with `cat`, was refused, and waited. Privacy & Security had
  nothing to switch on.
- **What changed**: the script asks Tart whether it sees its image. Nothing that `bash`
  starts reads a file on that disk any more, and `bash` needs no access of its own.
  [Set it up](../../operations/mac-check.md#set-it-up)
- **Still open**: the first result of a real commit.
- **Verification**: recorded in the pull request.
