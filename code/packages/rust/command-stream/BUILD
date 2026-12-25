cargo fmt --package command-stream -- --check
cargo clippy --locked -p command-stream --all-targets -- -D warnings
cargo clippy --locked -p command-stream -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p command-stream --all-features --no-deps
cargo test --locked -q -p command-stream
cargo test --locked -q --release -p command-stream
# Pure computation over the caller's bytes: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
