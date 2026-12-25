# One test run: with coverage on Linux, plain elsewhere. The exhaustive typo walk is #[ignore]d here (see README).
if [ "$(uname)" = "Linux" ]; then cargo tarpaulin -p mosaic-warrant-gate --engine llvm --include-files 'mosaic-warrant-gate/src/*' --fail-under 95 --out Stdout --skip-clean -- --nocapture; else cargo test --locked -p mosaic-warrant-gate -- --nocapture; fi
