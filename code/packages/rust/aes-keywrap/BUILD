cargo fmt --package coding_adventures_aes_keywrap -- --check
cargo clippy --locked -p coding_adventures_aes_keywrap --all-targets -- -D warnings
cargo clippy --locked -p coding_adventures_aes_keywrap -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p coding_adventures_aes_keywrap --no-deps
cargo test --locked -q -p coding_adventures_aes_keywrap
cargo test --locked -q --release -p coding_adventures_aes_keywrap
# no_std: build it, and with it its dependencies, for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p coding_adventures_aes_keywrap --target thumbv7em-none-eabihf
# Pure computation: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
