cargo test --locked -p data-matrix -- --nocapture
# Pure library: no capability, in the manifest, the generated module or the code.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
# Line-coverage gate. Linux only (tarpaulin), with no "is it installed" skip:
# a missing tool must fail the build.
if [ "$(uname -s)" = "Linux" ]; then cargo tarpaulin --locked -p data-matrix --lib --tests --engine llvm --skip-clean --include-files 'data-matrix/src/*' --fail-under 95 --out Stdout; fi
