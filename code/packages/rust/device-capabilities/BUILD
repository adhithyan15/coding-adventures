cargo fmt --package device-capabilities -- --check
cargo clippy --locked -p device-capabilities --all-targets -- -D warnings
cargo clippy --locked -p device-capabilities -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p device-capabilities --all-features --no-deps
cargo test --locked -q -p device-capabilities
cargo test --locked -q --release -p device-capabilities
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
