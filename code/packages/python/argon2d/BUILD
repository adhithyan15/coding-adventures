# build-tool: deps=python/test-bootstrap,python/blake2b
PYTHONPATH=src:../test-bootstrap/src:../blake2b/src uv run --no-project --with coverage python -m coverage run --source=src/coding_adventures_argon2d tests/test_argon2d.py
PYTHONPATH=src:../test-bootstrap/src:../blake2b/src uv run --no-project --with coverage python -m coverage report --fail-under=80 --show-missing
