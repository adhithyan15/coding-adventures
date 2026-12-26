cargo fmt --package print-raster -- --check
cargo clippy --locked -p print-raster --all-targets -- -D warnings
cargo clippy --locked -p print-raster -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p print-raster --all-features --no-deps
cargo test --locked -q -p print-raster
cargo test --locked -q --release -p print-raster
# no_std: build it, without and with the testing fake, for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p print-raster --target thumbv7em-none-eabihf
cargo build --locked -p print-raster --target thumbv7em-none-eabihf --features testing
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
