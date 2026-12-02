# build-tool: deps=python/test-bootstrap
uv venv --quiet --clear
uv pip install --no-deps -e ../test-bootstrap --quiet
uv pip install -e . --quiet
.venv/bin/python tests/test_handler.py
