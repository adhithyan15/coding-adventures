---
category: CI & GitHub Actions
---

# A timing label must precede the complete continued command

When timing a multi-line shell command such as an `env -u NAME VALUE=...` invocation continued onto the next line, place the `TIMEFORMAT` assignment before the first line and prefix that first command with `time`. Inserting the label inside the continuation makes it an argument to `env`; the environment setup can then run without the intended executable. Keep the continuation and executable together, and test the actual multi-line `time env ...` form in the shell contract.

This was caught during review before the workflow ran; it is a prevention lesson, not a reported CI failure.
