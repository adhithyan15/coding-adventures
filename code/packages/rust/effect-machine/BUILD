cargo fmt --package effect-machine -- --check
cargo clippy --locked -p effect-machine --all-targets -- -D warnings
cargo clippy --locked -p effect-machine -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p effect-machine --all-features --no-deps
cargo test --locked -q -p effect-machine
cargo test --locked -q --release -p effect-machine
# The crate is no_std + alloc: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p effect-machine --target thumbv7em-none-eabihf
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
