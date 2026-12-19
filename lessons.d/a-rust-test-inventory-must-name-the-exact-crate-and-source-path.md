---
category: Rust
---

# A Rust test inventory must name the exact crate and source path

A workspace can have sibling adapter and firmware crates with separate `src/lib.rs` files and different test declarations. A count without its crate and path can attribute tests to the wrong contract boundary.

When recording a source inventory, bind each count to the repository revision, exact package manifest/crate, exact source or test path, source blob, and counting rule. Report inline `#[test]` declarations separately from integration-test declarations and from sibling crates. Do not treat a declaration count as executed tests, coverage, target compilation, or hardware evidence; those require their own command and result record.
