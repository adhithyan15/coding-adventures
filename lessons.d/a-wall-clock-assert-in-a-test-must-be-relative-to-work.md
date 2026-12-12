---
category: Testing & coverage
---

# A wall-clock assert in a test must be relative to work timed on the same machine, not a bare number

**What went wrong.** `hnl-aig/tests/hostile_resources.rs` pinned the ceiling
symbol view (5,242,880 symbols of 256-byte names, about 1.6 GB of fixture) with
`assert!(secs < 2.0)`. It took about 1 s locally and 5.9 s on the shared
`macos-latest` runner (PR #21122). The same runner ran the ceiling chain
*faster* than local, so the CPU was not the cause. The likely cause is memory
pressure on the large fixture: the timed pass was the first to touch 1.3 GB of
names after they were built.

**Fix.** Time a *floor* on the same input and machine, after an untimed warm-up
pass: the work any correct implementation must do (here, one read of every name
word plus one sort of a 16-byte key per symbol). Then assert
`secs < max(target, k * floor)`, with `k = 4`. On reference hardware the floor
is small, so the bar is still the target (2 s). On a slow or pressured runner
the bar scales with the machine. A quadratic path still fails by orders of
magnitude and an O(N log N x L) fallback by about an order, which is the
property worth pinning. Take the least of several floor samples: noise only
lengthens a sample.

**Do differently.**
- Never write a bare wall-clock bound in a test that runs on shared CI runners.
- Make the floor cheap and representative. A byte-at-a-time fold was slower
  than the code under test; that made the bar meaningless, so use word reads.
- Keep memory bounds exact. They come from a counting allocator and do not
  depend on the machine.
- Do not skip, ignore or loosen the test to get green.
