cargo fmt --package brother-ql-lang -- --check
cargo clippy --locked -p brother-ql-lang --all-targets -- -D warnings
cargo clippy --locked -p brother-ql-lang -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p brother-ql-lang --all-features --no-deps
cargo test --locked -q -p brother-ql-lang
cargo test --locked -q --release -p brother-ql-lang
# no_std: build it for a target that has no std.
rustup target add thumbv7em-none-eabihf
cargo build --locked -p brother-ql-lang --target thumbv7em-none-eabihf
# Pure computation over the caller's bytes: the empty capability profile and committed certificate are re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
