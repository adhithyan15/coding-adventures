# The oracle crate (intel4004-gatelevel) simulates every flip-flop in software, so the
# 10 000-cycle x 64-lane checks are run in the RELEASE profile (minutes faster).
cargo test --locked --release -p ingot4-netlist -- --nocapture
# The hostile-input attack tests also run in DEBUG, where arithmetic overflow panics.
cargo test --locked -q -p ingot4-netlist --test hostile_input --test hostile_resource --test hostile_fuzz
cargo clippy --locked -p ingot4-netlist --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot4-netlist --no-deps
# The library is pure: no capability, no unsafe, no FFI (the analyzer reads the sources).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked --release -p ingot4-netlist --lib --tests --engine llvm --skip-clean --include-files 'ingot4-netlist/src/*' --fail-under 95 --out Stdout; fi
