# needs-toolchain: python
mix format --check-formatted
mix compile --warnings-as-errors
mix test --cover
mix run --no-compile bin/self_corpus_runner.exs
python3 ../../../scripts/warrant_negctl.py -- mix run --no-compile bin/self_corpus_runner.exs --sabotage always-pass
python3 ../../../scripts/bootstrap_harness_conformance.py
