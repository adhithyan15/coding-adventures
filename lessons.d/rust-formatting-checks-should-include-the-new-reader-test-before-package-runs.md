---
category: Rust
---

# Rust formatting checks should include the new reader test before package runs

`cargo fmt --check` found only layout differences in the new proof-side test. Format the
changed Rust source and test files before running package validation so style failures do not
interrupt the test sequence.
