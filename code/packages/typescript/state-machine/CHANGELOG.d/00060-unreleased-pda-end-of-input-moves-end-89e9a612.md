## Unreleased - PDA end-of-input moves end, or say that they do not

- `processSequence` no longer runs out of memory on an epsilon loop, and
  `accepts` no longer cuts epsilon moves at `rules + 1` and returns a verdict.
  Both now use one planner that detects a loop exactly (also one that grows the
  stack) and allows at most `MAX_EPSILON_STEPS` (65,536) moves. Otherwise they
  throw `EpsilonLimitError` (`EPSILON_LIMIT_EXCEEDED`), and `processSequence`
  applies none of the end-of-input moves.
