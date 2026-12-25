cargo build --locked --bin play-tactics2d
cargo test --locked --all-targets -- --nocapture
cargo test --locked --release --all-targets -- --nocapture
cargo run --locked --release -- --mode headless --floor 1 --frames 180 --demo --verify-replay
cargo run --locked --release -- --mode ascii --floor 1 --frames 60 --demo
cargo run --locked --release -- --mode headless --floor 2 --frames 180 --demo --verify-replay
cargo run --locked --release -- --mode headless --floor 3 --frames 180 --demo --verify-replay
