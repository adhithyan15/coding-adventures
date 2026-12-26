## Unreleased — #22950 — the data pointer no longer wraps at 256

- Fix: `BrainfuckVM` ran on a `u8_wrap` VM, which masks every arithmetic
  result, so in the interpreter `>` returned to cell 0 after 256 steps (the
  compiled tier did not). Cells still wrap: their arithmetic is typed `u8`.
