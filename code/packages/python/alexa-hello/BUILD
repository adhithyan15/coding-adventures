# build-tool: deps=python/test-bootstrap
uv venv --quiet --clear
uv pip install --no-deps -e ../test-bootstrap --quiet
uv pip install -e ".[dev]" --quiet
.venv/bin/python -m coverage run --source=src/alexa_hello tests/test_handler.py
.venv/bin/python -m coverage report --fail-under=80 --show-missing
