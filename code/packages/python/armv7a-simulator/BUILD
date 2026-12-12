# build-tool: deps=python/test-bootstrap,python/simulator-protocol
uv venv .venv --quiet --no-project --clear
uv pip install --python .venv ruff --quiet
.venv/bin/python -m ruff check src/ tests/
PYTHONPATH="src:../test-bootstrap/src:../simulator-protocol/src:tests" python3 tests/run_tests.py
