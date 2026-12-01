# KILN05 regex cross-check test-profile optimization

## Status

The package-local BUILD command is implemented and the exact full command
passed locally on Rust 1.100.0 with `RUST_TEST_THREADS=4`. Its Cargo-reported
compile time was 22.48s and its seven test-binary durations sum to 295.96s, for
an approximate 318.44s phase total; shell wall time was not captured for this
run. All 28 unit tests and eight cross-check tests passed with the same reported
corpus counts as the baseline and temporary candidate. Hosted CI validation is
pending; these local results do not establish hosted CI timing.

## Goal

The `regex-engine` Cargo test action currently runs six integration-test
binaries with eight deterministic cross-check tests. A baseline on Rust 1.100.0
with a four-core CPU quota and `RUST_TEST_THREADS=4` took 1769.188 seconds.
`find` took 670.93 seconds and Unicode checks took 637.41 seconds; all eight
cross-checks and 28 unit tests passed. Test output reported the existing
minimum counts satisfied. The source tree had no explicit Cargo profile
overrides, so tests used Cargo's default unoptimized test profile.

Keep every test body, loop count, oracle comparison, skip rule, and
minimum checked-count assertion unchanged while measuring a package-scoped
`opt-level = 2` test profile. Preserve debug assertions and overflow checks.
Do not use the release profile or change the integration-test layout in this
experiment.

## Scoped profile

Pass Cargo's named-package test-profile settings as `--config` arguments to the
`regex-engine` BUILD command only. Apply `opt-level=2`,
`debug-assertions=true`, and `overflow-checks=true` to `regex-engine` and its
resolved reference-regex development dependency closure in this workspace:
`regex`, `regex-automata`, `regex-syntax`, `aho-corasick`, and `memchr`. Do not
use a wildcard package override. These command-line settings affect this one
package test invocation; do not add them to the shared Rust workspace manifest
or broaden their effect to other workspace tests.

The 18 arguments use the form
`--config profile.test.package.<crate>.<setting>=<value>` and appear before
Cargo's `--` separator. All keys and values are plain ASCII without shell
quoting, so the same BUILD command can run under POSIX shells and Windows
`cmd`. Cargo 1.100.0 accepts these overrides. Keep `--locked`, the selected
package, `-- --nocapture`, and all six integration-test binaries unchanged.
Do not change the production dependency graph, random seeds, test corpus sizes,
or asserted semantics.

The workspace root `Cargo.toml` must remain unchanged by this optimization.
Although the neutral repository-input fixture describes the Rust workspace
manifest boundary, the active selector and package cache path do not apply it
to `rust/regex-engine`. An invocation-local BUILD change is selected with the
package and participates in its package hash.

## Measurement and acceptance

1. Use the exact 18 Cargo `--config` arguments in the `regex-engine` BUILD
   command; verify Cargo applies the requested profile to the six named crates.
2. On the same Rust toolchain, local CPU quota, and target directory, run the
   exact full `regex-engine` test command sequentially against baseline and
   candidate, each with `RUST_TEST_THREADS=4`. Record compile and test time
   separately where output permits. Do not remove or reduce any generated
   cases. If shell wall time is not recorded, label the sum of Cargo phase
   durations as approximate rather than reporting it as measured wall time.
3. Compare test inventories and every reported checked count, then run the
   package's Clippy and formatting checks.

Adopt the profile only if every existing test passes and the unchanged corpus
shows a meaningful reduction in total wall time without an unacceptable
resource regression. Report the number of runs, measured compile and test
times, toolchain, CPU quota, and any uncertainty. State explicitly whether a
single local measurement is below the ten-minute target; do not imply that a
local run proves the CI target meets that goal. Keep the previously proposed
single-binary consolidation as a separate fallback experiment, not part of
this profile change.
