#!/usr/bin/env bash
set -euo pipefail

uv venv .venv --quiet --no-project --clear
uv pip install --python .venv -e ".[dev]" --quiet
.venv/bin/python -m ruff check src tests
.venv/bin/python -m pytest tests/ -v
.venv/bin/python ../../../specs/fixtures/process-table-v1/test-adapters/python/replay.py
