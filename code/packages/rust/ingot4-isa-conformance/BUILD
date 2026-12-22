cargo fmt --package ingot4-isa-conformance -- --check
cargo clippy --locked -p ingot4-isa-conformance --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot4-isa-conformance --no-deps
# The vectors and properties drive the gate-level 4004 oracle and the HNL netlist simulator
# thousands of times: release profile only (same reason as ingot4-isa).
cargo test --locked -q -p ingot4-isa-conformance --release
# The library is pure: no capability.  The committed effect certificate is re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --emit-cert effect_certificate.json
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
