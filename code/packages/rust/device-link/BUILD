cargo fmt --package device-link -- --check
cargo clippy --locked -p device-link --all-targets -- -D warnings
cargo clippy --locked -p device-link -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p device-link --all-features --no-deps
cargo test --locked -q -p device-link
cargo test --locked -q --release -p device-link
# The crate is no_std: build it, without and with the fakes, for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p device-link --target thumbv7em-none-eabihf
cargo build --locked -p device-link --target thumbv7em-none-eabihf --features fake
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
