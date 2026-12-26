cargo fmt --package coding_adventures_network_join -- --check
cargo clippy --locked -p coding_adventures_network_join --all-targets -- -D warnings
cargo clippy --locked -p coding_adventures_network_join -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p coding_adventures_network_join --no-deps
cargo test --locked -q -p coding_adventures_network_join
cargo test --locked -q --release -p coding_adventures_network_join
# no_std: build it, and with it its dependencies, for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p coding_adventures_network_join --target thumbv7em-none-eabihf
# Pure computation: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
