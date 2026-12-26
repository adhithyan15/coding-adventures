cargo build --locked --bin play-duel2d
cargo test --locked --all-targets -- --nocapture
cargo test --locked --release --all-targets -- --nocapture
cargo run --locked --release -- --mode headless --stage 1 --frames 240 --latency 4 --demo --verify-rollback
cargo run --locked --release -- --mode headless --stage 2 --frames 240 --latency 4 --demo --verify-rollback
cargo run --locked --release -- --mode headless --stage 3 --frames 240 --latency 4 --demo --verify-rollback
cargo run --locked --release -- --mode ascii --stage 1 --frames 60 --demo
