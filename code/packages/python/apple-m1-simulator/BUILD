# build-tool: deps=python/test-bootstrap,python/simulator-protocol
uv run --no-project --with ruff ruff check src/ tests/
PYTHONPATH=src:../test-bootstrap/src:../simulator-protocol/src:tests uv run --no-project --with coverage python -m coverage run --source=src/apple_m1_simulator tests/run_tests.py
PYTHONPATH=src:../test-bootstrap/src:../simulator-protocol/src:tests uv run --no-project --with coverage python -m coverage report --fail-under=80 --show-missing
