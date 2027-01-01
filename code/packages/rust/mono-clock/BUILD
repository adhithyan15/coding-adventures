cargo fmt --package mono-clock -- --check
cargo clippy --locked -p mono-clock --all-targets -- -D warnings
cargo clippy --locked -p mono-clock -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p mono-clock --all-features --no-deps
cargo test --locked -q -p mono-clock
cargo test --locked -q --release -p mono-clock
# The core is no_std: build it, without and with the simulated clock (alloc), for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p mono-clock --target thumbv7em-none-eabihf
cargo build --locked -p mono-clock --target thumbv7em-none-eabihf --features sim
# Only the opt-in std adapter touches the host; the declared capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
