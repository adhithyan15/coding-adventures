# KILN05 regex cross-check test-profile optimization

## Status

Implemented and locally validated for the `regex-engine` workspace package.
On Rust 1.100.0, a four-core quota, and `RUST_TEST_THREADS=4`, the default
profile control took 1769.188s total (13.24s test-profile compilation). A
temporary `--config` candidate took 320.440s (27.05s compilation); the full run
with the committed manifest took 287.822s (1.96s warm profile setup). All 28
unit tests and eight cross-check tests passed, with every reported corpus count
preserved. Hosted CI validation is pending; these local results do not establish
hosted CI timing.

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

## Profile

Use Cargo's named-package test-profile overrides for `regex-engine` and the
resolved reference-regex development dependency closure present in this
workspace: `regex`, `regex-automata`, `regex-syntax`, `aho-corasick`, and
`memchr`. Set `opt-level = 2`, `debug-assertions = true`, and
`overflow-checks = true` for each package. Do not use a wildcard package
override. The same named third-party overrides can affect other workspace test
targets that use these crates; document that scope when choosing the final
manifest settings.

The existing `cargo test -p regex-engine` command and six integration-test
binaries remain unchanged. Do not change the production dependency graph,
random seeds, test corpus sizes, or asserted semantics.

## Measurement and acceptance

1. Use a temporary Cargo `--config` override to measure the candidate before
   changing the workspace manifest.
2. On the same Rust toolchain, local CPU quota, and target directory, run the
   exact full `regex-engine` test command sequentially against baseline and
   candidate, each with `RUST_TEST_THREADS=4`. Record compile and test time
   separately where output permits and report total wall time. Do not remove or
   reduce any generated cases.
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
