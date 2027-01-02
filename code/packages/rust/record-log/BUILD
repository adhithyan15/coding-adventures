cargo fmt --package record-log -- --check
cargo clippy --locked -p record-log --all-targets -- -D warnings
cargo clippy --locked -p record-log -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p record-log --all-features --no-deps
cargo test --locked -q -p record-log
cargo test --locked -q --release -p record-log
# Pure computation (the medium is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
