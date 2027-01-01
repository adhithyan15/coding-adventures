---
category: Testing & coverage
---

# Timing assertions on shared CI runners need a deterministic counter and an input ratio wide enough that linear and quadratic are far apart

**What went wrong.** The Rust parser's `stays_linear_with_one_correction_per_statement`
(PR #21934) compared wall-clock time for 500 and 2,000 statements and allowed
9x. Linear is 4x and quadratic is 16x, so the margin over linear was only
about 2x. On a heavily loaded `macos-latest` runner (the job ran for 3.5
hours) it measured 12.5x. The same test is 4.1x on a quiet machine. Taking
the best of three runs did not absorb the noise.

**Fix.** Assert first on a deterministic meter. Here that is
`GrammarParser::relex_stats()`: attempts must grow exactly 8x and charged
work at most 9x for 8x the input. Keep a wall-clock check only for costs the
meter cannot see, and space the sizes so the classes are far apart. 500
vs 4,000 statements gives about 8x for linear and 64x for quadratic, and the
bound is 24x, three times linear.

**Do differently.**
- A complexity test needs a counter it can assert on exactly.
- Put a timing bound at least 3x above the expected linear ratio, and at
  least 2x below the quadratic one. Widen the input ratio until both hold.
- Run a negative control that injects the quadratic, e.g. a cache scan with
  no index, and confirm the test fails.

