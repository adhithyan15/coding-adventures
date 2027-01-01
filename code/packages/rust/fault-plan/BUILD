cargo fmt --package fault-plan -- --check
cargo clippy --locked -p fault-plan --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p fault-plan --no-deps
cargo test --locked -q -p fault-plan
cargo test --locked -q --release -p fault-plan
# Pure computation: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
