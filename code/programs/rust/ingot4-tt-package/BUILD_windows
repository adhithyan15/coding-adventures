# The Tiny Tapeout package for Ingot-4 (PF46 section 14, issue #21022).
# CI has no Icarus Verilog, Verilator or Yosys.  The testbench (package/test, `make`) and the lint and synthesis
# runs are done LOCALLY and recorded in the README.  This BUILD runs the part that needs none of them: `check`
# regenerates, in memory, every file of package/ (the core Verilog from hnl-verilog, the wrapper, info.yaml, docs,
# the testbench, the program images and expectations from the golden corpus) and fails when a committed file
# differs by one byte, is missing, or is stray (rerun `cargo run -- gen`, then the local tools).
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
cargo run --locked -q -- check
# Narrow capability declaration (reads and writes regular files in two directories), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
