cargo fmt --package event-hub -- --check
cargo clippy --locked -p event-hub --all-targets -- -D warnings
cargo clippy --locked -p event-hub -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p event-hub --all-features --no-deps
cargo test --locked -q -p event-hub
cargo test --locked -q --release -p event-hub
# Pure computation (events are passed in and pulled out): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
