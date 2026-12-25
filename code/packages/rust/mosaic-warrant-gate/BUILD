cargo test --locked -p mosaic-warrant-gate -- --nocapture
cargo test --locked --release -p mosaic-warrant-gate --test typos -- --nocapture
if [ "$(uname)" = "Linux" ]; then cargo tarpaulin -p mosaic-warrant-gate --engine llvm --include-files 'mosaic-warrant-gate/src/*' --fail-under 95 --out Stdout --skip-clean; fi
