cargo fmt --package ingot4m-sim -- --check
cargo clippy --locked -p ingot4m-sim --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot4m-sim --no-deps
cargo test --locked -q -p ingot4m-sim
# The library is pure: no capability.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
