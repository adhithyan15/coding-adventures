#!/bin/bash
# check.sh: the hardware-free checks of the BVM20 bench and the Board VM qualification lab.
# The build tool has no lane for code/fixtures (it builds code/packages/<lang> and
# code/programs/<lang> only), so these crates are listed in code/BUILD-EXEMPTIONS and
# checked here instead: run it before a hardware run and before any push.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

( cd "$here/../qualification"
  cargo fmt -- --check
  cargo clippy --locked --all-targets -- -D warnings
  cargo test --locked -q
)
( cd "$here/host"
  cargo fmt -- --check
  cargo clippy --locked --all-targets -- -D warnings
  cargo test --locked -q
  cargo run --locked -q -- emit target/bvm-emit
  python3 ../test_core.py target/bvm-emit
  python3 ../test_compare_interp.py
  python3 ../interp/micropython/test_workloads.py
  python3 ../test_publish_copy.py
  python3 ../test_analyze.py
  python3 ../test_w0_summary.py
  python3 ../test_extra_features.py
  python3 ../test_fast_size.py
  python3 ../test_stack_depth.py
)
# The firmware crate is no_std; only the release profile aborts on panic as the
# firmware does. Embedded builds compile one module in, taken from the bench host.
( cd "$here/firmware"
  cargo fmt -- --check
  cargo run --locked -q --manifest-path ../host/Cargo.toml -- emit target/bvm-emit toggle
  cargo clippy --release --locked --features live,board-esp32 -- -D warnings
  BVM_BENCH_EMBEDDED_MODULE=target/bvm-emit/toggle.bvm cargo clippy --release --locked --features embedded,board-esp32 -- -D warnings
  cargo clippy --release --locked --features live,board-uno-r4 -- -D warnings
  BVM_BENCH_EMBEDDED_MODULE=target/bvm-emit/toggle.bvm cargo clippy --release --locked --features embedded,board-uno-r4 -- -D warnings
  cargo clippy --release --locked --features live,board-pico -- -D warnings
  # BVM27 W0's measurement and static-RAM-comparison variants.
  for board in esp32 uno-r4 pico; do
    cargo clippy --release --locked --features "live,w0,board-$board" -- -D warnings
    cargo clippy --release --locked --features "live,small-endpoint,board-$board" -- -D warnings
  done
  BVM_BENCH_EMBEDDED_MODULE=target/bvm-emit/toggle.bvm cargo clippy --release --locked --features embedded,board-pico -- -D warnings
  # BVM25 5.4's size probe, which no image ships.
  for board in esp32 uno-r4 pico; do
    cargo clippy --release --locked --features "size-probe-fast,board-$board" -- -D warnings
  done
)
# BVM25 5.4: what the fast form costs each board, against its budget. Builds
# for all three targets (needs the toolchains build.sh uses); fails closed.
python3 "$here/fast_size.py"
echo "check.sh: all checks passed"
