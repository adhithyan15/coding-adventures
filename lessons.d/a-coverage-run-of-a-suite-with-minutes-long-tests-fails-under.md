---
category: Testing & coverage
---

# A coverage run of a suite with minutes-long tests fails under tarpaulin's default per-test timeout, so set --timeout

**What went wrong.** The whole-frame acceptance tests of `ingotg1-render` are `#[ignore]`d and run
420,000 clocks per frame. BUILD's coverage line adds `-- --include-ignored` so that the frame paths
count toward the gate. Tarpaulin then stopped with `Failed to run tests: Error: Timed out waiting
for test response` after about a minute, while the same tests pass in plain release runs.

**The fix.** Pass `--timeout 1800` to tarpaulin (its per-test limit, in seconds), and keep the
`--release` profile for the instrumented run so that the frames take about 25 seconds rather than
minutes. Do not drop the long tests from coverage to make the run short.
