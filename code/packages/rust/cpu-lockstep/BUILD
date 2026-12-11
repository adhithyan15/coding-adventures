cargo fmt --package cpu-lockstep -- --check
cargo clippy --locked -p cpu-lockstep --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p cpu-lockstep --no-deps
cargo test --locked -q -p cpu-lockstep
# The harness core builds, and its own (mock-driven) tests need no oracle crate: the adapters are feature-gated.
cargo build --locked -q -p cpu-lockstep --no-default-features
cargo test --locked -q -p cpu-lockstep --no-default-features --test runner_unit --test mutation_control --test hostile_oracles
# The hostile corpus also runs in the release profile (overflow checks off, optimiser on).
cargo test --locked -q -p cpu-lockstep --release --test hostile_input --test hostile_oracles --test hostile_fuzz
# The library is pure: no capability, test code included (the analyzer reads it).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
