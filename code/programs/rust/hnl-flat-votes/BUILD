# The external Yosys vote on the HNL flattener (assumption tcb.hnl.from-netlist-correct, #22227).
# CI has no Yosys.  The tool is run LOCALLY by votes.sh; this BUILD runs the part that needs none: `check`
# regenerates, in memory, the hierarchical Verilog, the flat Verilog (hnl_flat::from_netlist then hnl-verilog), the
# Yosys scripts and the mutants of every corpus design, hashes them, runs hnl-flat-check on every pair, and fails when a
# committed results/*.json no longer matches in its binding fields (identity and file hashes) or records a vote that did not pass (the converter, the
# writers, the Ingot-4 netlists or the corpus changed -> rerun votes.sh where yosys is installed).  The vote is an
# external witness and raises no rung.
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
cargo run --locked -q -- check
# Narrow capability declaration (reads and writes regular files in two directories), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
