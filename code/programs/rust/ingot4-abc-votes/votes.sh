#!/bin/sh
# votes.sh: have ABC (the `yosys-abc` of the Yosys distribution) re-decide every Ingot-4 SAT
# obligation, and write the committed receipt (code/specs/VER18-hardware-proofs.md section 6.8).
#
# This script only ORCHESTRATES.  Every file ABC reads is written by `ingot4-abc-votes gen`; every
# verdict is read, compared with the in-repository solver and refused if they differ by
# `ingot4-abc-votes record`.  The script holds no knowledge of any design.
#
#   usage:  sh votes.sh [WORKDIR]
#   needs:  cargo (the repository toolchain) and yosys-abc on PATH (override with ABC=/path/to/abc)
#   writes: receipts/abc-votes.txt   (commit it; CI runs `check`, which needs no ABC)
#
# Per file F in WORKDIR/files.txt, two independent ABC engines are run on the one-output circuit
# (the output is 1 exactly where every asserted edge of the obligation is true):
#     read_aiger F; strash; iprove        combinational equivalence of the output with 0
#     read_aiger F; strash; dsat          a SAT call on the output
# and their text goes to WORKDIR/F.iprove.log and WORKDIR/F.dsat.log.
set -u
umask 077
HERE=$(cd "$(dirname "$0")" && pwd)
ABC=${ABC:-yosys-abc}

if [ $# -ge 1 ]; then
  W=$1
  mkdir -p -- "$W" || exit 1
  if [ -L "$W" ] || [ ! -d "$W" ] || [ ! -O "$W" ] || [ -n "$(find "$W" -maxdepth 0 -perm /022 2>/dev/null)" ]; then
    echo "votes.sh: refusing $W: it must be a directory we own, not a symlink, and not group/other-writable" >&2
    exit 2
  fi
else
  W=$(mktemp -d "${TMPDIR:-/tmp}/ingot4-abc-votes.XXXXXX") || exit 1
fi

# Paths are pasted into ABC command strings: a plain character set only, absolute (so a leading
# "-" is never an option).  A shell glob, not grep: grep matches per line.
safe_path() {
  case $1 in
    /*) ;;
    *) return 1 ;;
  esac
  case $1 in
    *[!A-Za-z0-9_./+-]*) return 1 ;;
  esac
  return 0
}
W=$(cd -- "$W" && pwd) || exit 1
LC_ALL=C safe_path "$W" || { echo "votes.sh: unsafe characters in $W" >&2; exit 2; }

command -v "$ABC" >/dev/null 2>&1 || { echo "votes.sh: $ABC not found (set ABC=...)" >&2; exit 2; }

cd "$HERE" || exit 1
cargo run --locked --release -q -- gen --out "$W" || exit 1

"$ABC" -c "version" > "$W/abc-version.txt" 2>&1 || exit 1

while IFS= read -r f; do
  # File names are `<claim id with / as __>[.control].aig`: refuse anything else.
  case $f in
    *[!A-Za-z0-9_.+-]*|"") echo "votes.sh: unexpected file name $f" >&2; exit 2 ;;
  esac
  "$ABC" -c "read_aiger $W/$f; strash; iprove" > "$W/$f.iprove.log" 2>&1
  "$ABC" -c "read_aiger $W/$f; strash; dsat" > "$W/$f.dsat.log" 2>&1
done < "$W/files.txt"

cargo run --locked --release -q -- record --work "$W"
status=$?
echo "work directory: $W"
exit $status
