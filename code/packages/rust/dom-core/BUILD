cargo test --locked -p dom-core -- --nocapture
# The crate denies lossy `as` casts (src/lib.rs); clippy is what enforces it.
cargo clippy --locked -q -p dom-core --tests -- -D warnings
# The library is pure: no capability. The analyzer scans src/ only, including its
# #[cfg(test)] module; the integration tests in tests/ are not scanned.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
