cargo fmt --package printer-probe -- --check
cargo clippy --locked -p printer-probe --all-targets -- -D warnings
cargo clippy --locked -p printer-probe -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p printer-probe --all-features --no-deps
cargo test --locked -q -p printer-probe
cargo test --locked -q --release -p printer-probe
# no_std: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p printer-probe --target thumbv7em-none-eabihf
# Pure computation (every host service is injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
