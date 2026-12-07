---
category: Rust
---

# Cargo unit-test filters must target lib when integration harnesses parse custom arguments

A filtered `cargo test -p crate module::test` still launches every integration
test binary and forwards the filter to them. A custom `test-bootstrap` harness
may reject it as an unknown argument, making a passing unit test look like a
failed focused run. Add `--lib` when filtering unit tests in a package with
custom integration harnesses; run those integration targets separately with
their own supported arguments.
