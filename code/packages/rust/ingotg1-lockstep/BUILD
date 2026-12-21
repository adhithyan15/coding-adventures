cargo fmt --package ingotg1-lockstep -- --check
cargo clippy --locked -p ingotg1-lockstep --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ingotg1-lockstep --no-deps
# Debug profile (overflow checks on): the lock-step runs, the refusals, a sample of the mutation sweep and the doctests.
cargo test --locked -q -p ingotg1-lockstep
# The full single-cell sweep (5,446 mutated chips) and the two probes (timing: exhaustive over beam positions at one tick; decode: tested) are #[ignore]d in the debug profile: release.
cargo test --locked --release -q -p ingotg1-lockstep --test sweep -- --ignored full_sweep
# The library is pure: no capability.  The committed effect certificate is re-verified every build.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --timeout 1500 --locked -p ingotg1-lockstep --lib --tests --engine llvm --skip-clean --include-files 'ingotg1-lockstep/src/*' --fail-under 95 --out Stdout; fi
