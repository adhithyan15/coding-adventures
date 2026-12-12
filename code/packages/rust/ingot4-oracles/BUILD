cargo fmt --package ingot4-oracles -- --check
cargo clippy --locked -p ingot4-oracles --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingot4-oracles --no-deps
# Debug profile (overflow checks on): the adapter, the table, the fault plan, the hostile ROMs.
cargo test --locked -q -p ingot4-oracles --lib --test oracle --test units --test hostile
cargo test --locked -q -p ingot4-oracles --doc
# The three-way runs and the mutation sweeps drive the software gate-level model and thousands of
# simulators: release profile.  --include-ignored adds the full single-cell sweeps (G1, whole corpus).
cargo test --locked --release -q -p ingot4-oracles --test threeway --test mutation -- --include-ignored
cargo test --locked --release -q -p ingot4-oracles --test hostile
# The library is pure: no capability.  The committed effect certificate is re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
