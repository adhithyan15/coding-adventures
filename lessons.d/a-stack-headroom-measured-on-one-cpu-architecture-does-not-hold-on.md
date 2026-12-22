---
category: Testing & coverage
---

# A stack headroom measured on one CPU architecture does not hold on another

PR #22215 set the TypeScript `GrammarParser` frame limit at 6 frames per
rule (1,536 frames). That was 4.4 times below the earliest stack overflow
measured on x64 Linux (6,783 counted frames). A test re-measures the
overflow on every run and fails below four times. On the macOS arm64
runner, V8's frames are bigger and the same grammars overflowed at 5,819
frames, 3.8 times the limit, so the test failed there.

The test was right: the margin was a design requirement, and it had only
ever been checked on one architecture. The fix kept the requirement and
lowered the factor to 5 (1,280 frames, 4.5 times below the arm64
overflow). The documented depths changed with it (JSON arrays now stop at
90 levels instead of 109).

What to do:

- When a limit is derived from a measured stack (or any other resource
  that depends on the machine), measure it on every architecture CI runs:
  x64 and arm64 at least. The local container is x64 only, so CI is where
  arm64 is first seen.
- Keep the self-measuring headroom test. Don't loosen its threshold when
  it fails on a new platform; that is the test doing its job. Lower the
  limit, re-measure the costs, and update every document that quotes the
  numbers.

