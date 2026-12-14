---
category: Rust
---

# Tarpaulin's default 60 second test timeout kills a test that runs a 10^9-step fuel budget

`nib-semantics` has an N16 conformance test that must run the five-nested-loop
program to the default 10^9-step budget and see "not finished". That takes about
35 seconds in a plain debug build, so `cargo test` is fine, but
`cargo tarpaulin -p nib-semantics` aborted with "Timed out waiting for test
response" because tarpaulin kills a test that runs longer than 60 seconds and
the instrumented build is several times slower.

Run coverage for such a crate with `cargo tarpaulin -p <crate> --timeout 1500`.
Keep the slow default-budget test (the spec requires it at the default budget),
and make every other test use a small explicit fuel so only one test is slow.
