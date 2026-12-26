cargo fmt --package command-stream -- --check
cargo clippy --locked -p command-stream --all-targets -- -D warnings
cargo clippy --locked -p command-stream -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p command-stream --all-features --no-deps
cargo test --locked -q -p command-stream
cargo test --locked -q --release -p command-stream
# no_std: build it, without and with the test fake, for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p command-stream --target thumbv7em-none-eabihf
cargo build --locked -p command-stream --target thumbv7em-none-eabihf --features testing
# Pure computation over the caller's bytes: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
