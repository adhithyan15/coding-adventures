# Ingot-4 block claims (VER18; #20800, #20801): the SAT miter with a DRAT certificate, the full
# enumeration and the sabotage controls of the ALU, the decoder and the JCN condition.
# `check` regenerates every row (re-solves, re-checks the DRAT, re-runs the controls) and fails
# on any byte of difference from receipts/blocks.txt.  Regenerate with `cargo run --release -- gen`.
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
# The oracle crate (intel4004-gatelevel) simulates every gate in software: release profile.
cargo test --locked --release -q
# The sabotage and specification tests also run in DEBUG, where arithmetic overflow panics.
# (tests/hostile.rs is release only: every receipt check re-runs a 2^19 enumeration, ~40x slower in debug.)
cargo test --locked -q --test engine --test words --test specs --test pf46_semantics --test seq
cargo run --locked --release -q -- check
# Narrow capability declaration (one receipt file), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
