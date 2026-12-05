uv venv .venv --quiet --no-project --clear
uv pip install --python .venv ruff --quiet
.venv/bin/python -m ruff check src tests
PYTHONPATH="src:../test-bootstrap/src" python3 tests/run_tests.py
