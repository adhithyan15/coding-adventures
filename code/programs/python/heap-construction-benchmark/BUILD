# build-tool: deps=python/test-bootstrap,python/rank-statistics,python/microbenchmark,python/heap
uv venv .venv --quiet --no-project --clear --python 3.13
uv pip install --python .venv --no-deps -e ../../../packages/python/test-bootstrap -e ../../../packages/python/rank-statistics -e ../../../packages/python/microbenchmark -e ../../../packages/python/heap -e . --quiet
uv pip install --python .venv ruff mypy --quiet
.venv/bin/python -m ruff check src tests
.venv/bin/python -m ruff format --check src tests
.venv/bin/python -m mypy src tests
.venv/bin/python tests/run_tests.py
.venv/bin/python tests/verify_cli_smoke.py
