#!/usr/bin/env bash
set -euo pipefail

uv venv .venv --quiet --no-project --clear --python 3.13
# build-tool: deps=python/test-bootstrap
uv pip install --python .venv --no-deps -e ../test-bootstrap --quiet
uv pip install --python .venv -e .[dev] --quiet
.venv/bin/python -m ruff check src tests
.venv/bin/python -m ruff format --check src tests
.venv/bin/python -m mypy --strict src tests
# Preserve the current-main test-bootstrap suite and run the new pytest suites.
.venv/bin/python -m coverage erase
.venv/bin/python -m coverage run --parallel-mode tests/test_graph.py
.venv/bin/python -m coverage run --parallel-mode -m pytest -o addopts= tests/test_concurrent.py tests/test_concurrent_histories.py -v
.venv/bin/python -m coverage combine
.venv/bin/python -m coverage report --fail-under=95
