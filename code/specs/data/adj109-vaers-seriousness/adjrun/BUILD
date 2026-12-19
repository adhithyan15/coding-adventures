# ADJ109 adjrun: the Adj-Lang half of the seriousness-rulebook equivalence test (README 14).
# The full equivalence run (309,413 cases, about 50 min) is local only: rulebook/equivalence.py.
# CI checks the runner itself: format, lint, and its unit tests over the real rulebook.
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
