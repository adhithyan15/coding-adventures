cargo fmt --package brother-ql-raster -- --check
cargo clippy --locked -p brother-ql-raster --all-targets -- -D warnings
cargo clippy --locked -p brother-ql-raster -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p brother-ql-raster --all-features --no-deps
cargo test --locked -q -p brother-ql-raster
cargo test --locked -q --release -p brother-ql-raster
# no_std: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p brother-ql-raster --target thumbv7em-none-eabihf
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
