# The library is pure: no capability, test code included (the analyzer reads it).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo test --locked -p mosaic-semantics -- --nocapture
cargo clippy --locked -p mosaic-semantics --all-targets -- -D warnings
