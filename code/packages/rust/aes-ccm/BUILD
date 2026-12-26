cargo fmt --package coding_adventures_aes_ccm -- --check
# Everything runs twice: with the default features, and with the one that adds
# `decrypt_unauthenticated`, whose tests do not exist without it.
cargo clippy --locked -p coding_adventures_aes_ccm --all-targets -- -D warnings
cargo clippy --locked -p coding_adventures_aes_ccm --features unauthenticated-decrypt --all-targets -- -D warnings
cargo clippy --locked -p coding_adventures_aes_ccm -- -D warnings
cargo clippy --locked -p coding_adventures_aes_ccm --features unauthenticated-decrypt -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p coding_adventures_aes_ccm --no-deps
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p coding_adventures_aes_ccm --features unauthenticated-decrypt --no-deps
cargo test --locked -q -p coding_adventures_aes_ccm
cargo test --locked -q -p coding_adventures_aes_ccm --features unauthenticated-decrypt
cargo test --locked -q --release -p coding_adventures_aes_ccm
cargo test --locked -q --release -p coding_adventures_aes_ccm --features unauthenticated-decrypt
# no_std: build it, and with it its dependencies, for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p coding_adventures_aes_ccm --target thumbv7em-none-eabihf
cargo build --locked -p coding_adventures_aes_ccm --features unauthenticated-decrypt --target thumbv7em-none-eabihf
# Pure computation: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
