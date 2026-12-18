cargo fmt --package ingot8-oracle-ledger -- --check
cargo clippy --locked -p ingot8-oracle-ledger --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot8-oracle-ledger --no-deps
# Every test is an OBSERVED: test on both 8008 oracles; there is nothing to cover but the harness.
cargo test --locked -q -p ingot8-oracle-ledger
# The library is pure (no capability); the analyzer re-checks that every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
