# build-tool: deps=python/test-bootstrap,python/hash-functions
uv venv .venv --quiet --no-project --clear
uv pip install --python .venv ruff mypy --quiet
.venv/bin/python -m ruff check src tests
.venv/bin/python -m ruff format --check src tests
MYPYPATH="src:../hash-functions/src" .venv/bin/python -m mypy --strict --follow-untyped-imports src
MYPYPATH="src:../hash-functions/src:../test-bootstrap/src" .venv/bin/python -m mypy --strict --follow-untyped-imports --follow-imports=silent tests
PYTHONPATH="src:../test-bootstrap/src:../hash-functions/src" python3 tests/test_bloom_filter.py
