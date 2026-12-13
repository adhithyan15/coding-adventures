---
category: Rust
---

# Run Cargo doctests separately from other target selections

An attempted combined validation command selected library, integration and
documentation tests together. Cargo refused before running anything: doc tests
cannot be mixed with the other target selectors. Run the library/integration
selection first, then a separate cargo test with the doc selector. Count only
completed successful commands as verification; a rejected invocation provides
no test evidence.
