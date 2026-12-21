cargo fmt --package ingotg1-render -- --check
cargo clippy --locked -p ingotg1-render --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingotg1-render --no-deps
# The line-level tests run the real netlist (a few thousand clocks each) and the pure recovery tests run in every profile.
cargo test --locked -q -p ingotg1-render
# The whole-frame acceptance (420,000 clocks per frame, eight golden shaders per run) is #[ignore]d in the debug profile: run it in release.
cargo test --locked --release -q -p ingotg1-render -- --ignored full_frame
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p ingotg1-render --lib --tests --engine llvm --release --skip-clean --timeout 1800 --include-files 'ingotg1-render/src/*' --fail-under 95 --out Stdout -- --include-ignored; fi
