cargo test --locked -p state-machine-tokenizer -- --nocapture
cargo test --locked -p state-machine-tokenizer --release -- --nocapture
if [ "$(uname)" = "Linux" ]; then cargo tarpaulin -p state-machine-tokenizer --out Stdout --skip-clean; fi
