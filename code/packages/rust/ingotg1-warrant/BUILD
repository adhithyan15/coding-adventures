# GPU00 slice G1-12: the per-lane Warrant machine and its checked equality with the Rust lane model.
cargo fmt --package ingotg1-warrant -- --check
cargo clippy --locked -p ingotg1-warrant --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingotg1-warrant --no-deps
cargo test --locked -q -p ingotg1-warrant
# Regenerate both receipt rows (solve, re-check the DRAT, re-run the controls) and fail on any byte of
# difference from receipts/machine.txt.  Regenerate with `cargo run --release -p ingotg1-warrant -- gen`.
cargo run --locked --release -q -p ingotg1-warrant -- check
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p ingotg1-warrant --lib --tests --engine llvm --skip-clean --include-files 'ingotg1-warrant/src/*' --exclude-files 'ingotg1-warrant/src/main.rs' --fail-under 95 --out Stdout; fi
