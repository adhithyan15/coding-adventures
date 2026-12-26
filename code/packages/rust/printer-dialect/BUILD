cargo fmt --package printer-dialect -- --check
cargo clippy --locked -p printer-dialect --all-targets -- -D warnings
cargo clippy --locked -p printer-dialect -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p printer-dialect --all-features --no-deps
cargo test --locked -q -p printer-dialect
cargo test --locked -q --release -p printer-dialect
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
rustup target add thumbv7em-none-eabihf
cargo build --locked -q -p printer-dialect --target thumbv7em-none-eabihf
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
