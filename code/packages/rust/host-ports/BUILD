cargo fmt --package host-ports -- --check
cargo clippy --locked -p host-ports --all-targets -- -D warnings
cargo clippy --locked -p host-ports -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p host-ports --all-features --no-deps
cargo test --locked -q -p host-ports
cargo test --locked -q --release -p host-ports
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
