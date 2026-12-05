# build-tool: deps=python/os-architecture-simulator
set -eu
uv venv .venv --quiet --no-project --clear
uv pip install --python .venv -e '.[dev]' --quiet
.venv/bin/python -m ruff check src tests ../../../specs/fixtures/virtual-io-v1/test-adapters/python/replay.py
.venv/bin/python -m ruff format --check src tests ../../../specs/fixtures/virtual-io-v1/test-adapters/python/replay.py
.venv/bin/python -m pytest tests/ -v
.venv/bin/python ../../../specs/fixtures/virtual-io-v1/test-adapters/python/replay.py
