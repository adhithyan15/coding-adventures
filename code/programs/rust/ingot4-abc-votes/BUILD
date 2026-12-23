# An independent external vote on the Ingot-4 SAT obligations (code/specs/VER18-hardware-proofs.md section 6.8).
# CI has no ABC.  The tool is run LOCALLY by votes.sh; this BUILD runs the part that needs none: `check` regenerates, in
# memory, the AIGER file of every obligation of ingot4-proofs/receipts/blocks.txt and of its sabotage control, hashes it,
# re-solves it with the in-repository solver, and fails when the committed receipts/abc-votes.txt differs by one byte, or
# when any committed ABC verdict differs from ours (a disagreement fails).  A change to a netlist, a specification, the
# engine or the exporter makes `check` fail until `sh votes.sh` is rerun where yosys-abc exists and the receipt committed.
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release -q
cargo run --locked --release -q -- check
# Narrow capability declaration (reads and writes regular files in two directories), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
