# needs-toolchain: python
# The Darwin GHC bindist links CLT SDK stubs: use the matching CLT linker.
# Scope the selection to Cabal and its children, keeping other packages intact.
# `cabal test all` runs both suites: `spec` (units, L0 contracts, Level 1 matchers,
# 85-case test-bootstrap-v1 self-corpus, laziness / async-exception / budget-tree
# hazards, negative controls) and `pbt-v1-conformance` (the shared corpus, which
# must print `pbt-v1: 25/25`). Then `self-corpus-runner` replays the 85-case
# test-bootstrap-v1 fixture directly and `warrant_negctl.py` verifies `--sabotage always-pass`.
set -e
if [ "$(uname -s)" = Darwin ]; then export DEVELOPER_DIR=/Library/Developer/CommandLineTools; fi; cabal test all
if [ "$(uname -s)" = Darwin ]; then export DEVELOPER_DIR=/Library/Developer/CommandLineTools; fi; cabal build all
if [ "$(uname -s)" = Darwin ]; then export DEVELOPER_DIR=/Library/Developer/CommandLineTools; fi; cabal run -v0 self-corpus-runner
if [ "$(uname -s)" = Darwin ]; then export DEVELOPER_DIR=/Library/Developer/CommandLineTools; fi; python3 ../../../scripts/warrant_negctl.py -- cabal run -v0 self-corpus-runner -- --sabotage always-pass
