# build-tool: deps=python/test-bootstrap,python/simulator-protocol
uv venv --quiet --clear
uv pip install --python .venv ruff --quiet
.venv/bin/ruff check src/ tests/
PYTHONPATH="src:../simulator-protocol/src:../test-bootstrap/src" python3 tests/run_tests.py
