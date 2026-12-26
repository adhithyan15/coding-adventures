cargo fmt --package effect-ledger -- --check
cargo clippy --locked -p effect-ledger --all-targets -- -D warnings
cargo clippy --locked -p effect-ledger -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p effect-ledger --all-features --no-deps
cargo test --locked -q -p effect-ledger
cargo test --locked -q --release -p effect-ledger
# Pure computation (medium and time are injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
