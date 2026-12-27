# build-tool: deps=python/test-bootstrap
# needs-toolchain: python
uv venv --quiet --clear
uv pip install pytest pytest-cov ruff --quiet
PYTHONPATH="src:../csv-parser/src:../test-bootstrap/src" uv run --no-project python -m pytest tests/ -v --cov=sensor_gap_task --cov-branch --cov-fail-under=95
PYTHONPATH="src:../csv-parser/src:../test-bootstrap/src" uv run --no-project python -m ruff check src/ tests/
