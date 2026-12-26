# The Tiny Tapeout package for Ingot-G1 (code/specs/GPU00-ingot-g1.md slice G1-13, issue #21676).
# CI has no Icarus Verilog, Verilator or Yosys.  The testbench (package/test, `make`) and package/checks/lint.sh and
# synth.sh are run LOCALLY and recorded in the README.  This BUILD runs the part that needs none of them: the pin
# model against the netlist (in release, every clock of every frame the testbench replays), and `check`, which
# regenerates every file of package/ in memory and fails when a committed file differs by one byte, is missing,
# or is stray (rerun `cargo run -- gen`, then the local tools).
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
cargo test --locked -q --release --test model -- --ignored
cargo run --locked -q -- check
# Narrow capability declaration (reads and writes regular files in one directory), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked --lib --tests --bins --engine llvm --skip-clean --include-files 'src/*' --fail-under 90 --out Stdout; fi
