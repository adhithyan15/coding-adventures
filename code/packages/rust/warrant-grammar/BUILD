# needs-toolchain: python
# WD-HARN1c: the shared negative-control checker (code/scripts/warrant_negctl.py) is called by
# adopter BUILD lines; its tests run here so editing the script reruns them (see repository_inputs.go).
cargo test -p coding_adventures_warrant_grammar
cargo test --locked -p coding_adventures_warrant_grammar --example emit_bool_model
cargo clippy -p coding_adventures_warrant_grammar --all-targets -- -D warnings
# VER04w 13.4: the cap and the width guards must hold in release too (a debug_assert! vanishes there).
cargo test --release -p coding_adventures_warrant_grammar --test bits_checker
cargo test --release -p coding_adventures_warrant_grammar --test bits_eval
# VER04y slice 3: the machine checker corpus, limits and hostile-input tests also run in release.
cargo test --release -p coding_adventures_warrant_grammar --test machine_checker
cargo test --release -p coding_adventures_warrant_grammar --lib bits::
# Depth caps must answer before a 2 MB stack runs out in release too (hostile chains, issue #21525).
cargo test --release -p coding_adventures_warrant_grammar --test hardware_walk_depth
cargo run -q -p coding_adventures_warrant_grammar --example regenerate -- --check
# CI-S16 at package level (issue #21974): scoped policy run for this
# package; generated-harness entries are gone, hand-written test
# entries remain tracked.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/warrant-grammar
python3 ../../../scripts/warrant_negctl.py -- cargo test -q -p coding_adventures_warrant_grammar --test self_corpus -- --sabotage always-pass
python3 ../../../scripts/warrant_syntax_corpus.py
python3 -m unittest discover -s ../../../scripts/tests -p test_warrant_syntax_corpus.py
python3 ../../../scripts/warrant_corpus_oracle.py
python3 -m unittest discover -s ../../../scripts/tests -p test_warrant_corpus_oracle.py
python3 -m unittest discover -s ../../../scripts/tests -p test_warrant_negctl.py
python3 -m unittest discover -s ../../../scripts/tests -p test_ver04p_domain_witnesses.py
cargo run -q -p coding_adventures_warrant_grammar --example gen_corpus -- --check
python3 ../../../specs/fixtures/warrant-vectors-synthetic-v1/generate.py --check
python3 -E -s -S -m unittest discover -s ../../../scripts/tests -p test_warrant_negctl_exact.py
python3 -E -s -S -m unittest discover -s ../../../scripts/tests -p test_warrant_prebuilt.py
python3 -E -s -S -m unittest discover -s ../../../scripts/tests -p test_warrant_process_linux.py
python3 -E -s -S -m unittest discover -s ../../../scripts/tests -p test_warrant_process_windows.py
python3 -E -s -S -m unittest discover -s ../../../scripts/tests -p test_warrant_lease_windows.py
