# needs-toolchain: python
# Runs every tests/test_*.lua (TF01 L0 contracts + 85-case test-bootstrap-v1,
# Level 1 expect matchers, VER05o pbt-v1 25/25, VER06p fuzz-v1 25/25 and 820 Go
# reference vectors), replays the standalone 85-case TF01 self-corpus CLI, and
# verifies sabotage mode via warrant_negctl.py.
cd tests && busted . --verbose --pattern=test_
lua bin/self_corpus_runner.lua
python3 ../../../scripts/warrant_negctl.py -- lua bin/self_corpus_runner.lua --sabotage always-pass
