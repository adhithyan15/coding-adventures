#!/bin/sh
# Emit the Rust host's edit0..edit9 modules and compare them with AWK's.
#
#   check_workloads.sh <board-vm-session> <scratch-dir>
#
# Builds `bvm-bench` (the bench's own host program) into <scratch-dir>.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
package=$(dirname "$here")
bench=$package/../../../fixtures/board-vm/esp32-bench/host
session=$1
scratch=$2
mkdir -p "$scratch/modules"
cargo build --locked -q --manifest-path "$bench/Cargo.toml" \
    --target-dir "$scratch/bench-target"
"$scratch/bench-target/debug/bvm-bench" emit "$scratch/modules" \
    edit0 edit1 edit2 edit3 edit4 edit5 edit6 edit7 edit8 edit9 >/dev/null
exec "${AWK:-awk}" -v bvm_command="$session" -v bvm_tmpdir="$scratch" \
    -v dir="$scratch/modules" -f "$package/src/bvm.awk" \
    -f "$here/workloads.awk" -f "$here/check_workloads.awk"
