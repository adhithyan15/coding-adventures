# needs-toolchain: python
PYTHONPATH="src:../sensor-gap-task/src:../csv-parser/src:../rank-statistics/src:../test-bootstrap/src" python3 -m pytest tests/ -v --cov=sensor_gap_baseline --cov-branch --cov-fail-under=95 --cov-report=term-missing
PYTHONPATH="src:../sensor-gap-task/src:../csv-parser/src:../rank-statistics/src:../test-bootstrap/src" python3 -m ruff check src/ tests/
