#!/usr/bin/env bash
set -euo pipefail
wheel=${1:?usage: run_bridges_wheel_consumer.sh <built wheel>}
case "$wheel" in /*) ;; *) echo 'wheel path must be absolute' >&2; exit 2 ;; esac
source_dir=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export UV_CACHE_DIR="$tmp/uv-cache" UV_NO_PROGRESS=1 UV_PYTHON_DOWNLOADS=never
uv venv --python /usr/bin/python3.13 "$tmp/venv" >/dev/null
uv pip install --python "$tmp/venv/bin/python" --offline --no-deps "$wheel" >/dev/null
cp "$source_dir/bridges_wheel_consumer.py.txt" "$tmp/consumer.py"
(cd "$tmp" && PYTHONPATH= "$tmp/venv/bin/python" -I consumer.py)
