# build-tool: deps=python/neural-framework,python/matrix,python/sensor-gap-baseline,python/sensor-gap-task,python/csv-parser,python/rank-statistics,python/test-bootstrap
# needs-toolchain: python
uv venv --quiet --clear --python 3.12
uv pip install --python .venv/bin/python pytest pytest-cov ruff --quiet
PYTHONPATH="src:../../../packages/python/neural-framework/src:../../../packages/python/matrix/src:../../../packages/python/sensor-gap-baseline/src:../../../packages/python/sensor-gap-task/src:../../../packages/python/csv-parser/src:../../../packages/python/rank-statistics/src:../../../packages/python/test-bootstrap/src" uv run --no-project --python .venv/bin/python python -m pytest tests/ -v --cov=sensor_gap_comparison --cov-branch --cov-fail-under=95 --cov-report=term-missing
PYTHONPATH="src:../../../packages/python/neural-framework/src:../../../packages/python/matrix/src:../../../packages/python/sensor-gap-baseline/src:../../../packages/python/sensor-gap-task/src:../../../packages/python/csv-parser/src:../../../packages/python/rank-statistics/src:../../../packages/python/test-bootstrap/src" uv run --no-project --python .venv/bin/python python -m ruff check src/ tests/
