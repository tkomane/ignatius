# The echo goes off before a password question - 27 December 2026

- **What was wrong**: the plain password prompt and the prompt for a hidden parameter showed
  the question first and turned the terminal echo off after it. A key typed in that short
  moment could appear on the screen. QA found this by reading the code. Nobody saw it happen.
- **What changed**: `src/cli/prompt.rs` turns the echo off first and then shows the question.
- **Not covered**: what is typed before the question shows, for example while the connection
  is being made, still appears, as with every program that leaves the echo on until it asks.
