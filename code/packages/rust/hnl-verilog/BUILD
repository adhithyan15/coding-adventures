cargo fmt -p hnl-verilog -- --check
cargo clippy --locked -p hnl-verilog --all-targets -- -D warnings
cargo test --locked -p hnl-verilog -- --nocapture
# The one-million-cell budget test is heavy in debug: run it in release.
cargo test --locked --release -p hnl-verilog -- --ignored --nocapture
# The committed Verilog of the Ingot-4 tops must be byte-identical to what the writer produces now. Regenerate with `cargo run -p hnl-verilog --example golden -- gen`.
cargo run --locked -q -p hnl-verilog --example golden -- check
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p hnl-verilog --no-deps
# The library is pure: no capability, no unsafe, no FFI (the analyzer reads the sources).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked --release -p hnl-verilog --lib --tests --engine llvm --skip-clean --include-files 'hnl-verilog/src/*' --fail-under 95 --out Stdout; fi
