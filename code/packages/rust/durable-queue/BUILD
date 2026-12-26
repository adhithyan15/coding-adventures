cargo fmt --package durable-queue -- --check
cargo clippy --locked -p durable-queue --all-targets -- -D warnings
cargo clippy --locked -p durable-queue -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p durable-queue --all-features --no-deps
cargo test --locked -q -p durable-queue
cargo test --locked -q --release -p durable-queue
# Pure computation (medium, policies and time are injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
