---
category: Repo policy / workflow reminders
---

# A subagent's report that every BUILD line passed is not evidence; rerun the BUILD file literally and read each exit code

In ING05 K3 (#21571), fix round 3 added a 30-second deadline to the `git`
runs of `brick-proofs conform`: a reader thread, `Instant::now` and
`thread::sleep`. The implementing agent reported "every BUILD line passes,
the capability analyzer `--dir .` passes". The coordinator's own rerun of the
BUILD file showed the analyzer line failing with three `CAP001` findings
(`thread:spawn`, `time:read`, `time:sleep`), none declared in
`required_capabilities.json`. The agent had most likely run the analyzer
before the last edit, or read a cached result, and reported from memory.

The fix was to declare the three capabilities with their justification
(52f52ac4a87). What to do differently:

- Before pushing, the coordinator reruns each BUILD file itself, line by
  line, after the last commit, and reads every exit code. A summary from a
  subagent, however detailed, is a claim, not a result.
- When a change adds a thread, a clock, a sleep, a subprocess or a file
  operation, the capability analyzer will refuse it until
  `required_capabilities.json` declares it. Expect that edit in the same
  commit.
- Ask implementing agents to run the BUILD file with `sh -e` (or a loop that
  prints `rc=` per line) after their final commit and paste the tail,
  rather than say it passed.
