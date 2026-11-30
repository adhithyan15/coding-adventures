---
category: Rust
---

# Group related proof-case values instead of suppressing the argument-count lint

The `branch_law` test helper took separate arguments for the true and false
branches in addition to the type, universe and expected result. Clippy flagged
the eight-argument function under `too_many_arguments`.

Bundle the two alternatives as a tuple. Related values stay together at the
call site, and the helper remains below the lint limit without an exception.
