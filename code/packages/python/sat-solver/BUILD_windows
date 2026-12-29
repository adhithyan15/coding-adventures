# needs-toolchain: python
# build-tool: deps=python/test-bootstrap
uv venv --quiet --clear
uv pip install -e ../test-bootstrap -e . --quiet
uv pip install pytest pytest-cov ruff --quiet
uv run --no-project ruff check src/ tests/
uv run --no-project python -m pytest tests/ -v --cov=coding_adventures_sat_solver --cov-branch --cov-report=term-missing --cov-fail-under=95
