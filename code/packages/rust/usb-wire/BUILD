cargo fmt --package usb-wire -- --check
cargo clippy --locked -p usb-wire --all-targets -- -D warnings
cargo clippy --locked -p usb-wire -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p usb-wire --all-features --no-deps
cargo test --locked -q -p usb-wire
cargo test --locked -q --release -p usb-wire
# no_std: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p usb-wire --target thumbv7em-none-eabihf
# Pure computation over the caller's bytes: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
