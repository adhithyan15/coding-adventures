cargo fmt --package print-media -- --check
cargo clippy --locked -p print-media --all-targets -- -D warnings
cargo clippy --locked -p print-media -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p print-media --all-features --no-deps
cargo test --locked -q -p print-media
cargo test --locked -q --release -p print-media
# The crate is no_std + alloc: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p print-media --target thumbv7em-none-eabihf
# Pure computation (values in, values out): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
