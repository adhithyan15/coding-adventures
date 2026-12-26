cargo fmt --package printer-model -- --check
cargo clippy --locked -p printer-model --all-targets -- -D warnings
cargo clippy --locked -p printer-model -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p printer-model --all-features --no-deps
cargo test --locked -q -p printer-model
cargo test --locked -q --release -p printer-model
# The crate is no_std + alloc: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p printer-model --target thumbv7em-none-eabihf
# Pure computation (values in, values out): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
