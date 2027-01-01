# The Verilog and Yosys spike of Ingot-G1 (code/specs/GPU00-ingot-g1.md section 6.5, slice G1-07).
# CI has no Yosys and no Verilator.  The tools are run LOCALLY by votes.sh; this BUILD runs the part that needs
# none: `check` regenerates, in memory, the Verilog that hnl-verilog writes for build_top(4, 8) and build_top(2, 8)
# and the derived Verilator allowed-warnings lists, hashes them, re-derives every number the netlist fixes (flops,
# BUF census, dead cells) and fails when a committed results/*.json or allowed/*.txt no longer matches.
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
cargo run --locked -q -- check
# Narrow capability declaration (reads and writes regular files in the directories named on the command line).
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked --lib --tests --engine llvm --skip-clean --include-files 'src/*' --fail-under 95 --out Stdout; fi
