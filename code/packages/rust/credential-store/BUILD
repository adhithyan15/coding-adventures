cargo fmt --package credential-store -- --check
cargo clippy --locked -p credential-store --all-targets -- -D warnings
cargo clippy --locked -p credential-store -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p credential-store --all-features --no-deps
# Debug (overflow checks): everything but the exploring tests, which are
# ignored without optimisation and run in the release line below.
cargo test --locked -q -p credential-store
cargo test --locked -q --release -p credential-store
# The longer searches that take a few minutes. `full_store_media_faults` and
# `full_store_two_cuts_two_faults` take too long for CI: see README.md.
cargo test --locked -q --release -p credential-store --lib -- --ignored full_store_no_media_fault full_store_two_faults full_counter full_format full_replay
# The crate is no_std without alloc: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p credential-store --target thumbv7em-none-eabihf
cargo build --locked -p credential-store --features provisioning --target thumbv7em-none-eabihf
# Pure computation (the flash region and the time are injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
