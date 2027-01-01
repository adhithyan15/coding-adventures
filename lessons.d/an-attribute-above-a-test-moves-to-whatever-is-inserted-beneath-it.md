---
category: Rust
---

# An attribute above a test moves to whatever is inserted beneath it

A script inserted a new test before the first `#[test]` of a module's section.
In `board-vm-esp32` that point lay between
`#[allow(clippy::assertions_on_constants)]` (and its comment) and the test the
allow was written for. The allow moved to the new test, and
`clippy --all-targets -D warnings` then failed on the old one. The package's
`BUILD` did not run clippy over test targets, so it stayed green, and the
failure was first reported as one that predated the change.

Insert a new item above the whole block of the item that follows (doc comment,
comments and attributes), never between an attribute and its item. Before
calling a lint failure old, run the same command on the base commit; finding
the offending line in the base is not the same check.
