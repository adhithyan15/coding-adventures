# needs-toolchain: python
uv venv --quiet --clear
uv pip install -e . --quiet
uv pip install pytest pytest-cov ruff --quiet
uv run --no-project ruff check src/ tests/
uv run --no-project python -m pytest tests/ -v --cov=coding_adventures_test_bootstrap --cov-fail-under=95
uv run --no-project python tests/self_corpus_runner.py
python3 ../../../scripts/warrant_negctl.py -- uv run --no-project python tests/self_corpus_runner.py --sabotage always-pass
python3 ../../../scripts/bootstrap_harness_conformance.py
# The pbt-v1 corpus is validated by an independent standard-library
# reference (code/scripts/pbt_conformance.py). The build tool selects
# this package when the corpus, the validator, its falsification
# tests, or tfv.py change (repository_inputs.go), so these lines are
# what actually run the validator at package level; the repo-wide
# metadata CI step no longer runs them on every PR (issue #21974).
python3 ../../../scripts/pbt_conformance.py
python3 -m unittest discover -s ../../../scripts/tests -p 'test_pbt_conformance.py'
# The fuzz-v1 corpus is validated the same way by its own independent
# reference (code/scripts/fuzz_conformance.py), selected on the same
# terms (issue #21974).
python3 ../../../scripts/fuzz_conformance.py
python3 -m unittest discover -s ../../../scripts/tests -p 'test_fuzz_conformance.py'
