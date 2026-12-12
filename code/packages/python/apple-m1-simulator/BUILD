# build-tool: deps=python/test-bootstrap,python/simulator-protocol
uv run --no-project --with ruff ruff check src/ tests/
PYTHONPATH="src:../test-bootstrap/src:../simulator-protocol/src:tests" python3 tests/run_tests.py
