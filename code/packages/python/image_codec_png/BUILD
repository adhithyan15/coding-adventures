# build-tool: deps=python/test-bootstrap
uv venv .venv --quiet --no-project --clear --python 3.13
uv pip install --python .venv ../pixel_container --quiet
uv pip install --python .venv ../lzss --quiet
uv pip install --python .venv ../zip --quiet
uv pip install --python .venv -e .[dev] --quiet
.venv/bin/python -m ruff check src tests
.venv/bin/python -m ruff format --check src tests
MYPYPATH="../test-bootstrap/src" .venv/bin/python -m mypy --follow-imports=silent src tests
PYTHONPATH="src:../test-bootstrap/src" .venv/bin/python tests/run_tests.py
