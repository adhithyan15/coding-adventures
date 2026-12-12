# build-tool: deps=python/test-bootstrap
uv venv .venv --quiet --no-project --clear --python 3.13
uv pip install --python .venv ruff mypy --quiet
.venv/bin/python -m ruff check src tests
.venv/bin/python -m mypy src
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_canonical_cbor.py
