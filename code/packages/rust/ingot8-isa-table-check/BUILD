cargo fmt --package ingot8-isa-table-check -- --check
cargo clippy --locked -p ingot8-isa-table-check --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot8-isa-table-check --no-deps
# The tests drive both oracles over all 256 first bytes: the gate-level model is slow, so allow about two minutes.
cargo test --locked -q -p ingot8-isa-table-check
# The library is pure: no capability.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
