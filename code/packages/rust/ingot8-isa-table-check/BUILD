cargo fmt --package ingot8-isa-table-check -- --check
cargo clippy --locked -p ingot8-isa-table-check --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot8-isa-table-check --no-deps
# The tests drive both oracles over all 256 first bytes: the gate-level model is slow, so allow about two minutes.
cargo test --locked -q -p ingot8-isa-table-check
# The library is pure: no capability.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --timeout 1500 --locked -p ingot8-isa-table-check --lib --tests --engine llvm --skip-clean --include-files 'ingot8-isa-table-check/src/*' --fail-under 95 --out Stdout; fi
