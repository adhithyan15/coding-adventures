PYTHONPATH="src:../test-bootstrap/src" python3 tests/run_tests.py
# The TRIG-REF-1 fixture (code/specs/fixtures/trig-reference-v1) is generated, not
# written. The build tool selects this package when the fixture, its generator, the
# oracle or the validator changes (repository_inputs.go), so these lines are what
# actually run the generator's byte-for-byte --check, its sensitivity gates and the
# validator tests (PHY00a 6.4 step 5). The C/Rust/bc cross-checks run inside the
# tests when gcc, rustc and bc exist (they are skipped, not faked, when absent).
PYTHONPATH="src" python3 ../../../scripts/generate_trig_reference_fixture.py --check --no-external
PYTHONPATH="src" python3 -m unittest discover -s ../../../scripts/tests -p test_trig_reference_fixture.py
PYTHONPATH="src" python3 ../../../scripts/generate_trig_reference_dart_fixtures.py --check
PYTHONPATH="src" python3 -m unittest discover -s ../../../scripts/tests -p test_trig_reference_dart_fixtures.py
