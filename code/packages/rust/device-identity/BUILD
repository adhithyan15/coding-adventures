cargo fmt --package device-identity -- --check
cargo clippy --locked -p device-identity --all-targets -- -D warnings
cargo clippy --locked -p device-identity -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p device-identity --all-features --no-deps
cargo test --locked -q -p device-identity
cargo test --locked -q --release -p device-identity
# no_std: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p device-identity --target thumbv7em-none-eabihf
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
