# The external votes on the HNL-to-Verilog writer (code/specs/hnl-verilog.md section 11).
# CI has no Yosys, Icarus or Verilator.  The tools are run LOCALLY by votes.sh; this BUILD runs the part that needs
# none: `check` regenerates, in memory, the writer's Verilog, the gold model and the testbenches of every corpus design,
# hashes them, and fails when a committed results/*.json no longer matches byte for byte (writer, converter, Ingot-4
# netlists, gold or testbench generator changed -> rerun votes.sh where the tools are installed).
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
cargo run --locked -q -- check
# Narrow capability declaration (reads and writes regular files in two directories), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
