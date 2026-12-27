# build-tool: deps=python/test-bootstrap
# needs-toolchain: python
PYTHONPATH="src:../csv-parser/src:../test-bootstrap/src" python3 -m pytest tests/ -v --cov=sensor_gap_task --cov-branch --cov-fail-under=95
PYTHONPATH="src:../csv-parser/src:../test-bootstrap/src" python3 -m ruff check src/ tests/
