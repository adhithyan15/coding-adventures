# build-tool: deps=python/process-table python/virtual-deadline-queue python/os-architecture-simulator
set -eu
uv venv .venv --quiet --no-project --clear
uv pip install --python .venv -e '.[dev]' --quiet
.venv/bin/python -m ruff check src tests ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/replay.py ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/verify_machine.py
.venv/bin/python -m ruff format --check src tests ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/replay.py ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/verify_machine.py
.venv/bin/python -m pytest tests/ -v
.venv/bin/python ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/replay.py
PYTHONPATH=../os-architecture-simulator/src .venv/bin/python ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/verify_machine.py
