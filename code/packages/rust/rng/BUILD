cargo fmt --package rng -- --check
cargo clippy --locked -p rng --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p rng --no-deps
cargo test --locked -p rng -- --nocapture
cargo test --locked -q --release -p rng
# Pure computation: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
