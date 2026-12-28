# Sixteen colours can be read on any background - 28 December 2026

- **What was wrong**: with 16 colours the background is not painted, but the text was
  white, grey, green, yellow or cyan. In a stock xterm with a white background your SQL,
  the results, `[PROD]` and the table name in the question before a `DELETE` could not be
  seen. No theme helped. On black, key names and the focused border were dark blue, at
  2.2:1. A test of `0.1.0-rc.2` in Linux terminal programs found both.
- **What changed**: `basic_16` in `src/ui/theme.rs` is one table for every theme. Text
  takes the terminal's own foreground. Bright red marks danger and production, bright blue
  marks focus, key names and SQL keywords. The rest is bold, dim, reversed or said in
  words. 256 colours and more are unchanged.
- **What this costs**: at 16 colours, strings, numbers, success and warnings no longer
  have a colour of their own. No green, yellow or cyan in xterm's palette reads on white.
- **Verification**: the tests compute the contrast of every token in every theme, and of
  every drawn cell of the `DELETE` question and the key guide, against black and white:
  4.5:1 for text and 3:1 for the two colours. With the old values they fail at 1.00:1.
  xterm 390 under Xvfb, PostgreSQL 18.7, white and black background, was looked at before
  and after, also with the themes `light` and `auto`, and with 256 colours.
- **Still open**: a light Windows console takes the same path and was not looked at. xterm
  does not draw dim text lighter on a white background, so hints look like other text
  there.
