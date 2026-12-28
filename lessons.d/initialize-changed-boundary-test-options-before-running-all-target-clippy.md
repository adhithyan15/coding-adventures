---
category: Rust
---

# Initialize changed boundary-test options before running all-target Clippy

The new SafeX parameter admission tests passed, but all-target Clippy denied
assigning a field immediately after `Options::default()`. Construct the test
options with struct update syntax and keep later mutations only when the test
moves to another boundary. This preserves test semantics without suppressing
the lint; rerun the affected tests and the all-target check.
