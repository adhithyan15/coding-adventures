# Ingot-4 ISA as a Warrant machine (#22229 slice 1, VER04y): the SAT miter with DRAT and LRAT certificates
# against the Rust ingot4-isa model, one row per instruction class, plus sabotage controls that replay.
# `check` re-solves every row, re-checks every certificate and fails on any byte of difference from
# receipts/isa-equiv.txt.  Regenerate with `cargo run --release -- gen`.
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release -q
# The unit and hostile-input tests also run with overflow checks on.
cargo test --locked -q --lib --test evidence
cargo run --locked --release -q -- check
# Capability declaration (the binary reads and writes receipts/isa-equiv.txt only), re-checked every build.
# The analyzer does not analyze the dependencies, third-party ones included (see src/lib.rs).
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
