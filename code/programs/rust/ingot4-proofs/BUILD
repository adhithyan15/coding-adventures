# Ingot-4 block and whole-CPU claims (VER18; #20800, #20801, #20802, #20804, #20806): the SAT miter with a DRAT certificate, the
# enumeration and the sabotage controls of the ALU, the decoder, the JCN condition, the program
# counter (W = 8, 12), the accumulator + carry, the return stack and the register file.
# `check` regenerates every row (re-solves, re-checks the DRAT, re-runs the controls) and fails
# on any byte of difference from receipts/blocks.txt.  Regenerate with `cargo run --release -- gen`.
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
# The oracle crate (intel4004-gatelevel) simulates every gate in software: release profile.
cargo test --locked --release -q
# The sabotage and specification tests also run in DEBUG, where arithmetic overflow panics.
# tests/hostile.rs is included: hostile input must run with overflow checks (measured: hostile about 70 s,
# mem about 40 s, the whole debug line about 2 minutes).
cargo test --locked -q --test engine --test words --test specs --test pf46_semantics --test seq --test mem --test reset_inv --test hostile --test cpu_layout
cargo run --locked --release -q -- check
# Whole-CPU step-refinement claims (#20806): same byte-for-byte rule against receipts/cpu.txt.  The CPU
# tests (tests/cpu*.rs, the gate-edit sweep included) run in the release test line above; cpu_layout
# is also run in debug.  Regenerate with `cargo run --release -- gen-cpu`.
cargo run --locked --release -q -- check-cpu
# Release-gate evidence (VER18 8.8, #20808): every receipt row becomes one assurance claim row in
# evidence/hw-claims.json (method, rung, cites, assumptions).  check-evidence regenerates the manifest from the
# committed receipts and fails on any byte of difference, so a receipt change without
# `cargo run --release -- gen-evidence` is red.  Then ca-assurance-report reads the manifest back with its own,
# independent receipt reader: it reads the two receipt files (SHA-256 checked), requires every row to equal its
# receipt line, refuses an unknown assumption id, a missing minimum assumption, a kind/method/closure mismatch, a
# rung it does not recompute and any row above `checked`, and prints the rows.  The trust root is the explicit
# --repo-root (the signed catalogue and the unsigned proposal are read only from there; a copy below this package is
# refused), the receipts resolve against --package-dir.  The receipts themselves are re-run by `check` and
# `check-cpu` above.
cargo run --locked --release -q -- check-evidence
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_assurance_report -- --check-hw-claims evidence/hw-claims.json --repo-root ../../../.. --package-dir .
# Narrow capability declaration (one receipt file), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
