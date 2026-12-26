cargo fmt --package idempotency-store -- --check
cargo clippy --locked -p idempotency-store --all-targets -- -D warnings
cargo clippy --locked -p idempotency-store -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p idempotency-store --all-features --no-deps
cargo test --locked -q -p idempotency-store
cargo test --locked -q --release -p idempotency-store
# Pure computation (the medium is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
