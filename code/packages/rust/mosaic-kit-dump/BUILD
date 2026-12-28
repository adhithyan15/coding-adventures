# The only capability is the binary writing the dump files (see
# required_capabilities.json). The analyzer runs first: CAP003 (a construct it
# cannot read) is never waivable.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo test --locked -p mosaic-kit-dump -- --nocapture
cargo clippy --locked -p mosaic-kit-dump --all-targets -- -D warnings
