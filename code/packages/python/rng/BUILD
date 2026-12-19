# build-tool: deps=python/test-bootstrap
PYTHONPATH="src:../test-bootstrap/src" python3 tests/run_tests.py
# The rng-v1 corpus is validated by an independent standard-library
# reference (code/scripts/rng_conformance.py), not by this package. The
# build tool selects this package when the corpus, the validator, or its
# falsification tests change (repository_inputs.go), so these lines are
# what actually run the validator at package level; the repo-wide metadata
# CI step no longer runs them on every PR (issue #21974).
python3 ../../../scripts/rng_conformance.py
python3 -m unittest discover -s ../../../scripts/tests -p test_rng_conformance.py
