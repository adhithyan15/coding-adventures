cargo test --locked -q -p data-matrix-decode
# The property, fault and fuzz suites are also run optimised: this is how the
# library ships, and release arithmetic (no overflow checks) must behave too.
cargo test --locked -q -p data-matrix-decode --release
# Pure library: no capability, in the manifest, the generated module or the code.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
