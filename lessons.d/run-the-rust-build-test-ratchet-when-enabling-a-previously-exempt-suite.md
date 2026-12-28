---
category: CI & GitHub Actions
---

# Run the Rust BUILD test ratchet when enabling a previously exempt suite

The native GC adapter change added tests to `gc-core-capi/BUILD`. Its tests
passed locally, but the metadata job failed because the crate still had a
CI-S17 exception for running only `cargo check`.

When a BUILD starts running a Rust crate's tests, run
`python3 code/scripts/rust_build_test_policy.py check --base-ref origin/main`.
Remove the stale entry in `code/specs/data/rust-build-tests/allowlist.json`
in the same change and run the check again. A test run validates the
selected tests. This check validates the BUILD and its ratchet together.
