---
category: Rust
---

# Tests that spawn Cargo need the configured Rust toolchain on PATH

The CRC reference control test invokes `cargo` from a bounded child process. The
first local run failed before exercising a control because the shell had not
activated the repository's Rust toolchain, so the child could not resolve
`cargo`. This was an environment setup failure, not a Rust test result.

Before running tests that spawn Cargo, source the configured Rust activation
script in the same shell. Confirm `cargo --version` there before interpreting a
child launch failure as a product or test defect.
