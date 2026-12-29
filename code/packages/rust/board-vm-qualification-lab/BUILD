# Host-only qualification fixtures for Board VM (BVM14). No attached hardware is needed.
cargo fmt -p board-vm-qualification-lab -- --check
cargo clippy --locked -p board-vm-qualification-lab --all-targets -- -D warnings
cargo test --locked -p board-vm-qualification-lab -- --nocapture
