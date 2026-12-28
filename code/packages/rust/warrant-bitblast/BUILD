# needs-toolchain: python
# VER04w slice 5: the bit-blast backend, the lowering and the differential against the evaluator.
cargo test --locked -p warrant-bitblast
# VER04w 8.1: the backend is shaped like hw-proof's BvDomain but must never depend on it.
f=$(cargo tree --locked -e all -p warrant-bitblast) && ! echo "$f" | grep -q hw-proof
cargo clippy --locked -p warrant-bitblast --all-targets -- -D warnings
# The width guards and the preconditions must hold in release too (a debug_assert! vanishes there);
# the differential is 24 million exhaustive cases, so release is also the fast way to run it.
cargo test --locked --release -p warrant-bitblast --test hostile
cargo test --locked --release -p warrant-bitblast --test aggregates
cargo test --locked --release -p warrant-bitblast --test differential
# The harness must go red when the check is sabotaged (WD-HARN1c).
python3 ../../../scripts/warrant_negctl.py -- cargo test -q --release -p warrant-bitblast --test differential -- --sabotage always-pass
if [ "$(uname)" = "Linux" ]; then cargo tarpaulin -p warrant-bitblast --out Stdout --skip-clean --timeout 900 --fail-under 95 --include-files 'warrant-bitblast/src/*'; fi
