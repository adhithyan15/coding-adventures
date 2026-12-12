---
category: Testing & coverage
---

# Custom Rust test-bootstrap suites do not accept cargo test-name filters

Several Rust integration targets in this repository use `test-bootstrap` rather
than libtest. Cargo still passes a trailing test-name filter to the executable,
but the custom harness rejects it as an unknown argument. Select the integration
target with `cargo test --test <target>` and run the complete target; do not
pass an individual Rust test name unless that target explicitly supports it.
