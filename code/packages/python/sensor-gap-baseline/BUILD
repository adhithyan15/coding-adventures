# build-tool: deps=python/csv-parser,python/rank-statistics,python/test-bootstrap
# needs-toolchain: python
uv venv --quiet --clear
uv pip install pytest pytest-cov ruff --quiet
PYTHONPATH="src:../sensor-gap-task/src:../csv-parser/src:../rank-statistics/src:../test-bootstrap/src" uv run --no-project python -m pytest tests/ -v --cov=sensor_gap_baseline --cov-branch --cov-fail-under=95 --cov-report=term-missing
PYTHONPATH="src:../sensor-gap-task/src:../csv-parser/src:../rank-statistics/src:../test-bootstrap/src" uv run --no-project python -m ruff check src/ tests/
