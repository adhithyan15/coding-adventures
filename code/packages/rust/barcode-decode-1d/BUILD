cargo test --locked -q -p barcode-decode-1d
# The property, fault and fuzz suites are also run optimised: this is how the
# library ships, and release arithmetic (no overflow checks) must behave too.
cargo test --locked -q -p barcode-decode-1d --release
# Pure library: no capability, in the manifest, the generated module or the code.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
# Line-coverage gate. Linux only (tarpaulin), with no "is it installed" skip:
# a missing tool must fail the build. Release, because the fuzz and fault
# suites take many minutes unoptimised.
if [ "$(uname -s)" = "Linux" ]; then cargo tarpaulin --locked --release -p barcode-decode-1d --lib --tests --engine llvm --skip-clean --include-files 'barcode-decode-1d/src/*' --fail-under 95 --out Stdout; fi
