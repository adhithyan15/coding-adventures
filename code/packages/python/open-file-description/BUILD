#!/usr/bin/env bash
set -eu

uv venv .venv --quiet --no-project --clear
uv pip install --python .venv -e '.[dev]' --quiet
.venv/bin/python -m pytest tests/ -v
.venv/bin/ruff check src tests ../../../specs/fixtures/open-file-description-v1/test-adapters/python/replay.py
.venv/bin/ruff format --check src tests ../../../specs/fixtures/open-file-description-v1/test-adapters/python/replay.py
.venv/bin/python ../../../specs/fixtures/open-file-description-v1/test-adapters/python/replay.py
