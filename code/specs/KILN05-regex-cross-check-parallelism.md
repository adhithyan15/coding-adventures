# KILN05 regex cross-check test parallelism

## Status

This profile proposes a bounded test-layout experiment for `regex-engine`.
It is not evidence of a speedup: the Cargo scheduling premise and local wall
time must be measured before adoption. If the measured change is not worthwhile
or it increases resource pressure, retain the current six integration-test
binaries.

## Goal

The `regex-engine` Cargo test action currently includes six integration-test
files with eight deterministic cross-check tests. The tests use local seeded
generators and each validates a distinct matching behavior against the `regex`
oracle. Keep every test body, loop count, oracle comparison, skip rule, and
minimum checked-count assertion unchanged while measuring whether combining
the files into one test executable lets libtest schedule those tests in
parallel.

## Profile

If the hypothesis is confirmed, place the six existing test sources under a
`tests/cross_check/` module directory and include them from one
`tests/cross_check.rs` integration-test crate. Preserve their module names and
keep all test functions as independent `#[test]` functions. Do not change the
package's production source, dependency graph, random seeds, test corpus sizes,
or asserted semantics.

The existing `cargo test -p regex-engine` command must discover and execute the
same eight cross-check tests exactly once, in addition to the existing unit
tests. No caller may rely on the old integration-test executable names; audit
repository references before moving the files.

## Measurement and acceptance

1. Verify Cargo's integration-test scheduling behavior with a small temporary
   fixture, not with a long benchmark.
2. Inspect the six test bodies for process-wide mutable state and side effects
   that would make concurrent execution unsafe.
3. On the same Rust toolchain and local CPU quota, run the unmodified baseline
   and candidate full `regex-engine` test command sequentially, each with
   `RUST_TEST_THREADS=4`. Record compile and test wall time separately where
   output permits, and report the total measured wall time. Do not remove or
   reduce any generated cases.
4. Compare test inventory and count assertions, then run the package's Clippy
   and formatting checks.

Adopt the layout only if all tests pass unchanged and repeated measurements
show a meaningful reduction in target test wall time without an unacceptable
resource regression. Report the number of runs, measured times, toolchain, CPU
quota, and any uncertainty; do not claim the CI target meets ten minutes from a
single local measurement.
