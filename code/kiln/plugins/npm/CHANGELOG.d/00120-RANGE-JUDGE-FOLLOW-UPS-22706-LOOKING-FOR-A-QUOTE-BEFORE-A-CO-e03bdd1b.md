- Range judge follow-ups (#22706). Looking for a quote before a comment now
  runs once over a line, so a long line without one no longer takes quadratic
  time (200 KiB: 31 s before, 10 ms after); the measurements are unchanged.
  A raw coverage value that is skipped may nest at most 64 deep (63 MiB of `[`
  cost 2.7 GiB before). The `gaps` fixture gains a `do`-`while` condition, the
  update of a loop that never runs and a throw inside `try`, and each fixture
  records the Node version that made it, checked against the pin.
