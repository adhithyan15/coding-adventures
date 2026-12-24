cargo build --locked --bin play-stealth2d
cargo test --locked --all-targets -- --nocapture
cargo test --locked --release --all-targets -- --nocapture
cargo run --locked --release -- --mode headless --stage 1 --frames 180 --demo --verify-replay --verify-render-list --verify-assets
cargo run --locked --release -- --mode ascii --stage 1 --frames 60 --demo
cargo run --locked --release -- --mode headless --stage 2 --frames 180 --demo --verify-replay
cargo run --locked --release -- --mode headless --stage 3 --frames 180 --demo --verify-replay
