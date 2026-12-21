# build-tool: deps=python/test-bootstrap
uv venv --quiet --clear
uv pip install ruff --quiet
uv run --no-project ruff check src/ tests/
PYTHONPATH="src:../test-bootstrap/src" python3 tests/run_tests.py
