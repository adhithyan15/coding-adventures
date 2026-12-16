cargo test --locked -p brick-models -- --nocapture
cargo clippy --locked -p brick-models --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p brick-models --no-deps
# The library is pure: no capability, no unsafe, no FFI (the analyzer reads the sources).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p brick-models --lib --tests --engine llvm --skip-clean --include-files 'brick-models/src/*' --fail-under 95 --out Stdout; fi
