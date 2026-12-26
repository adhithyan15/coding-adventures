# D212: Assert B1 panic-hook heap accounting

Extend the existing B1 tuple fixtures to verify that the no-op production
panic hook completes one heap measurement and bound check without a violation,
and that a deliberately allocating hook records a `not-deep-equal` bound failure
at the unchanged 128-byte limit while the native export still runs once. These
are focused Linux/local results; native macOS confirmation remains pending.
The change touches only the two existing B1 integration test files and does
not complete D202b or replay accepted adopter evidence.

The focused `b1_regen`, `b1_tuple_evidence`, and `b1_tuple_native_call` targets
pass (1/1, 1/1, and 4/4). Strict Clippy, rustfmt, and `git diff --check` pass.
