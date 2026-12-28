# VER04y slice 6b: discharge of a `refines` claim between two Warrant machines.
cargo test --locked -p warrant-machine
cargo test --locked --release -p warrant-machine
cargo clippy --locked -p warrant-machine --all-targets -- -D warnings
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
if [ "$(uname)" = "Linux" ]; then cargo tarpaulin -p warrant-machine --out Stdout --skip-clean --timeout 900 --fail-under 95 --include-files 'warrant-machine/src/*' --exclude-files 'warrant-machine/src/main.rs'; fi
