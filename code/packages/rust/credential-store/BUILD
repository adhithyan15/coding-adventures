cargo fmt --package credential-store -- --check
cargo clippy --locked -p credential-store --all-targets -- -D warnings
cargo clippy --locked -p credential-store -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p credential-store --all-features --no-deps
# Debug (overflow checks) for the public API; the explorer is far too slow
# without optimisation, so the unit tests run in release only.
cargo test --locked -q -p credential-store --test conformance --test errors --test fuzz_targets --test no_test_hooks
cargo test --locked -q -p credential-store --doc
cargo test --locked -q --release -p credential-store
# The exhaustive explorer at its long bounds, release only. `full_store_media_faults`
# takes about fifteen minutes and is run by hand; see README.md.
cargo test --locked -q --release -p credential-store --lib -- --ignored full_store_no_media_fault full_store_two_faults full_counter full_format full_replay
# The crate is no_std without alloc: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p credential-store --target thumbv7em-none-eabihf
cargo build --locked -p credential-store --features provisioning --target thumbv7em-none-eabihf
# Pure computation (the flash region and the time are injected): the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
