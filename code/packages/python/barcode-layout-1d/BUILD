uv venv .venv --quiet --no-project --clear
uv pip install --python .venv jsonschema ruff --quiet
.venv/bin/python -m ruff check src tests
PYTHONPATH="src:../paint-instructions/src:../test-bootstrap/src" .venv/bin/python tests/run_tests.py
