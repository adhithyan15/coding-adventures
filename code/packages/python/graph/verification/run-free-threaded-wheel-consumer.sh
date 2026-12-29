#!/usr/bin/env bash
set -euo pipefail

package_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
repo_root="$(git -C "$package_dir" rev-parse --show-toplevel)"
repo_real="$(realpath "$repo_root")"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/python-graph-wheel-consumer.XXXXXX")"
scratch_real="$(realpath "$scratch")"
case "$scratch_real/" in
  "$repo_real/"*)
    echo "wheel consumer scratch must be outside the checkout: $scratch_real" >&2
    rm -rf "$scratch"
    exit 1
    ;;
esac
trap 'rm -rf "$scratch"' EXIT

free_threaded_python="${PYGRAPH_FREE_THREADED_PYTHON:-3.13.17t}"
uv python install --no-bin "$free_threaded_python"
uv build --wheel --out-dir "$scratch/dist" "$package_dir"
wheel="$(find "$scratch/dist" -maxdepth 1 -name '*.whl' -print -quit)"
test -n "$wheel"
sha256sum "$wheel"

consumer_venv="$scratch/consumer-venv"
uv venv "$consumer_venv" --python "$free_threaded_python" --clear
uv pip install --no-config --python "$consumer_venv/bin/python" --no-deps "$wheel"
cat >"$scratch/consumer.py" <<'PY'
from pathlib import Path
import sys
import sysconfig

import graph
from graph import ConcurrentGraph, GraphRepr

gil_enabled = sys._is_gil_enabled()
free_threaded_build = sysconfig.get_config_var("Py_GIL_DISABLED")
site_packages = Path(sysconfig.get_paths()["purelib"]).resolve()
module_path = Path(graph.__file__).resolve()
assert free_threaded_build == 1, free_threaded_build
assert gil_enabled is False, gil_enabled
assert site_packages in module_path.parents, (site_packages, module_path)

for repr in (GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX):
    owner = ConcurrentGraph(repr)
    owner.add_edge("left", "right", 0.0)
    owner.add_edge("left", "left", 2.0)
    assert owner.neighbors("left") == frozenset({"left", "right"})
    assert owner.neighbors_weighted("left") == {"left": 2.0, "right": 0.0}
    assert owner.degree("left") == 2
    detached = owner.neighbors_weighted("left")
    detached["right"] = 99.0
    assert owner.neighbors_weighted("left")["right"] == 0.0
    try:
        owner.degree("missing")
    except KeyError as error:
        assert error.args == ("missing",)
    else:
        raise AssertionError("missing-node error")
    snapshot = owner.snapshot()
    assert snapshot.has_edge("left", "right")
    assert snapshot.edges() == frozenset({("left", "left", 2.0), ("left", "right", 0.0)})
    assert snapshot.neighbors("left") == frozenset({"left", "right"})
assert sys._is_gil_enabled() is False
print(f"PASS non-editable wheel consumer: {module_path}")
PY

unset PYTHONPATH
(cd "$scratch" && "$consumer_venv/bin/python" consumer.py)
