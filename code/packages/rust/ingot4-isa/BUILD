cargo fmt --package ingot4-isa -- --check
cargo clippy --locked -p ingot4-isa --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot4-isa --no-deps
# The footprint-exhaustive runs put the gate-level oracle in tens of thousands of states
# (~0.3 ms each), so the integration tests run in the release profile only.
cargo test --locked -q -p ingot4-isa --release
# The library is pure: no capability.  The committed effect certificate is re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --emit-cert effect_certificate.json
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
