# needs-toolchain: python
uv venv --quiet --clear
uv pip install -e . --quiet
uv pip install pytest pytest-cov ruff --quiet
uv run --no-project ruff check src/ tests/
uv run --no-project python -m pytest tests/ -v --cov=coding_adventures_test_bootstrap --cov-fail-under=95
uv run --no-project python tests/self_corpus_runner.py
python3 ../../../scripts/warrant_negctl.py -- uv run --no-project python tests/self_corpus_runner.py --sabotage always-pass
python3 ../../../scripts/bootstrap_harness_conformance.py
