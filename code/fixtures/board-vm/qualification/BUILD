# Host-only qualification fixtures for Board VM (BVM14). No attached hardware is needed.
# code/fixtures is not a language bucket, so the Rust toolchain is named explicitly.
# needs-toolchain: rust
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets -- --nocapture
