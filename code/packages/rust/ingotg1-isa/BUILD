cargo fmt --package ingotg1-isa -- --check
cargo clippy --locked -p ingotg1-isa --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingotg1-isa --no-deps
cargo test --locked -q -p ingotg1-isa
# The library is pure: no capability.  The committed effect certificate is re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p ingotg1-isa --lib --tests --engine llvm --skip-clean --include-files 'ingotg1-isa/src/*' --fail-under 95 --out Stdout; fi
