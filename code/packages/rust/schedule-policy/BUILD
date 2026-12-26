cargo fmt --package schedule-policy -- --check
cargo clippy --locked -p schedule-policy --all-targets -- -D warnings
cargo clippy --locked -p schedule-policy -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p schedule-policy --all-features --no-deps
cargo test --locked -q -p schedule-policy
cargo test --locked -q --release -p schedule-policy
# Pure computation (time and policy are parameters): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
