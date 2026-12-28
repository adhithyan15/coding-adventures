# The per-netlist output check of the HNL flattener (tcb.hnl.from-netlist-correct).
cargo fmt -p hnl-flat-check -- --check
cargo test --locked -p hnl-flat-check -- --nocapture
cargo clippy --locked -p hnl-flat-check --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p hnl-flat-check --no-deps
# The library is pure: no capability, no unsafe, no FFI (the analyzer reads the sources).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p hnl-flat-check --lib --tests --engine llvm --skip-clean --include-files 'hnl-flat-check/src/*' --fail-under 95 --out Stdout; fi
