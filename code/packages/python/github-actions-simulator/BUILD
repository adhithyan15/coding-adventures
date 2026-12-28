# build-tool: deps=python/test-bootstrap,python/sat-solver
# needs-toolchain: python
uv venv --quiet --clear
uv pip install -e ../test-bootstrap -e ../sat-solver -e ".[dev]" --quiet
uv run --no-project ruff check src/ tests/
uv run --no-project python -m pytest tests/ -q --cov=coding_adventures_github_actions_simulator --cov-branch --cov-report=term-missing --cov-fail-under=95
