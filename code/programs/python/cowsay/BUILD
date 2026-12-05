# build-tool: deps=python/test-bootstrap
uv run --no-project --with ruff ruff check .
PYTHONPATH=".:../../../packages/python/test-bootstrap/src" python3 tests/run_tests.py
