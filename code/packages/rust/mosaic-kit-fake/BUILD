# The library takes no capability, test code under src/ included (the analyzer
# reads it). It runs first: CAP003 (a construct it cannot read) is never waivable.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo test --locked -p mosaic-kit-fake -- --nocapture
cargo clippy --locked -p mosaic-kit-fake --all-targets -- -D warnings
