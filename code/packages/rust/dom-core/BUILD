cargo test --locked -p dom-core -- --nocapture
# The crate denies lossy `as` casts (src/lib.rs); clippy is what enforces it.
cargo clippy --locked -q -p dom-core --tests -- -D warnings
# The library is pure: no capability, test code included (the analyzer reads it).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
