#!/usr/bin/env bash
set -euo pipefail

package_dir=$(cd "$(dirname "$0")/.." && pwd)
python_bin=${PYTHON_BIN:-python3}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

"$python_bin" -m build --wheel --no-isolation --outdir "$tmp/dist" "$package_dir"
"$python_bin" -m venv "$tmp/venv"
"$tmp/venv/bin/python" -m pip install --no-index --no-deps "$tmp"/dist/*.whl
cp "$package_dir/tests/consumers/articulation_consumer.py.txt" "$tmp/consumer.py"
(
  cd "$tmp"
  export ARTICULATION_EXPECTED_VENV="$tmp/venv"
  "$tmp/venv/bin/python" -I consumer.py
)
