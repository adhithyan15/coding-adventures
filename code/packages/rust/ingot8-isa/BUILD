cargo fmt --package ingot8-isa -- --check
cargo clippy --locked -p ingot8-isa --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot8-isa --no-deps
# The integration tests drive the gate-level oracle (slow: about 0.3 ms per step), so they run in the release profile.
cargo test --locked -q -p ingot8-isa --release
# The library is pure: no capability.  The committed effect certificate is re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --emit-cert effect_certificate.json
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --timeout 1500 --locked -p ingot8-isa --lib --test model --test directed --release --engine llvm --skip-clean --include-files 'ingot8-isa/src/*' --fail-under 95 --out Stdout; fi
