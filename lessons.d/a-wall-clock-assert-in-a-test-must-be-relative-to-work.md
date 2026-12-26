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

### Follow-up (2026-12-22): the ratio flaked too; count the work instead

The `max(2 s, 4 x floor)` bar above failed 11 of 18 scheduled main runs (issue
#22493), at 4.2 to 9.4 times the floor, with the code unchanged. A ratio
cancels the machine only if both sides see the same load, and they did not.
The floor was the least of three samples, while the view was one sample taken
afterwards. The build tool runs other packages beside this one, so a
neighbour that started between the two (here `hnl-bricks-mem`'s release
shapes) landed on the view alone. Locally, 12 busy loops started just after
the floor turned a 1.4 s view into 6.5 s against a 0.52 s floor.

**Fix.** Assert the algorithm's work as counts. `StateSymbols::new_metered`
takes an injected `SymbolMeter`; production passes `()`, which compiles to
nothing. The test asserts:
- name bytes read are exactly twice the name bytes;
- key comparisons are at most `(N - 1) + 1.25 N ceil(log2 N)` and at least
  `2 (N - 1)`, the lower bound being what proves the meter is wired in;
- there are no full-name comparisons.

The counts were the same in every run, including one under 12 busy loops
(24.1 s of wall clock). An insertion-sort variant breaks the key bound 64
times over, and a whole-name sort breaks the full-name bound. Both report
through the same seam, in a test that runs on every build.

**Do differently.**
- A ratio to a floor is still a stopwatch. When the property is about an
  algorithm, count the algorithm's units. Seconds belong in the output as
  information.
- Give a count budget a lower bound as well as an upper one, so that a meter
  nobody calls fails the test instead of passing it.
- Check that "zero cost" really is zero, by instruction count rather than
  timing (`valgrind --tool=callgrind --toggle-collect=...`). Here the meter
  calls were free. Restructuring the function was not: the old early-exit
  byte loop picked up a reloaded table address, one extra instruction per
  name byte, until it was made branch-free.
- Tests that share a counting allocator must all take the file's lock, the
  new ones included. A new unlocked test pushed a neighbour's heap peak 2.4
  MB over its bound in a debug run.

### The same fix where the work is not yours to meter: `hnl-bricks-mem`

`hnl-bricks-mem/tests/hostile_release.rs` asserted 2 s per worst-case shape.
It failed 6 of 13 scheduled runs, each time while `hnl-aig`'s 1.6 GB ceiling
test ran in the same shard. A test's own `ONE_AT_A_TIME` mutex serializes
nothing against other packages. The expensive code lives in `hnl-builder`
and `gate-netlist-format`, so a meter in the library under test would not
have seen it. Two counts that already exist replaced the stopwatch:

- **The library's ledgers** (`usage()` just before `finish()`: the flat-work
  units and the storage peak). They are the cost model's charge, so they
  catch a bigger design or a changed model. They are blind to an
  implementation that does more work for the same design.
- **A counting allocator in the example**: allocation calls and bytes
  requested. These see that waste. A shape built twice has the same
  ledgers and 2.00 times the allocations. A builder mutated to copy its
  instance list every 4,096 cells comes in at 3.17 times. Allocation counts
  do not depend on hash seeds, because a collection grows by count, so all
  58 runs of three suites printed identical numbers.

**Do differently.** Give in-repo ledgers a tight margin (2%), and allocation
counts a wider one (10%) for the standard library's collections changing
between toolchains. Write down what neither count sees, such as a loop that
slows down without allocating, instead of implying the counts cover
everything the stopwatch did.

### The same again for a growth ratio: `html-lexer`

A `time(4N) / time(N) < 8` gate read 7.0 on an idle machine (#22452 review):
millisecond samples move too much, and retries under one load are not
independent. `tests/complexity_cwe_test.rs` now asserts counts in `[3.5, 4.5]`
from an injected `WorkMeter` and a per-thread counting allocator. The meter
only sees sites that report to it; the allocator also catches an unreported
buffer copy; neither catches an unreported loop that does not allocate.
