cargo test --locked -p hnl-bricks-mem -- --nocapture
# The hostile-input attack tests also run in the RELEASE profile, where arithmetic
# overflow wraps instead of panicking: the caps must hold without debug checks.
cargo build --locked -q -p hnl-bricks-mem --release --example bricks_mem_worst_case
cargo test --locked -q -p hnl-bricks-mem --release --test hostile_input --test hostile_resource --test hostile_arith --test hostile_fuzz --test hostile_release --test test_rom
cargo clippy --locked -p hnl-bricks-mem --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p hnl-bricks-mem --no-deps
# The library is pure: no capability, no unsafe, no FFI (the analyzer reads the sources).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p hnl-bricks-mem --lib --tests --engine llvm --skip-clean --include-files 'hnl-bricks-mem/src/*' --fail-under 95 --out Stdout; fi
