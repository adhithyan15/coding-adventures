cargo build --locked --bin play-quest2d
cargo test --locked --all-targets -- --nocapture
cargo test --locked --release --all-targets -- --nocapture
cargo run --locked --release -- --verify-assets
cargo run --locked --release -- --verify-quests
cargo run --locked --release -- --mode headless --region 1 --frames 180 --demo --verify-replay --verify-render-list
cargo run --locked --release -- --mode headless --region 2 --frames 180 --demo --verify-replay
cargo run --locked --release -- --mode headless --region 3 --frames 120 --demo --verify-replay
cargo run --locked --release -- --mode ascii --region 1 --frames 60 --demo
