cargo fmt --package ingot4x-isa -- --check
cargo clippy --locked -p ingot4x-isa --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot4x-isa --no-deps
# The fuzz and the footprint-exhaustive runs put the gate-level oracle in ~100,000 states
# (~0.3 ms each), so the tests run in the release profile only.
cargo test --locked -q -p ingot4x-isa --release
# Coverage leaves out tests/fuzz.rs and tests/directed.rs: they drive the gate-level oracle from
# several threads, which under llvm coverage counters runs for many minutes, and they add no
# line of this crate that the four suites below do not already reach.
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked --release -p ingot4x-isa --lib --test model --test symbolic --test lockstep --test defects --engine llvm --skip-clean --include-files 'ingot4x-isa/src/*' --fail-under 95 --out Stdout; fi
# The library is pure: no capability.  The committed effect certificate is re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
