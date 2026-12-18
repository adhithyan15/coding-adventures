cargo test --locked -q -p adj-provenance-graph
# PG-3 negative control: the build that skips V5 must miss exactly what
# tests/control.rs pins (the other integration tests expect V5 and are
# compiled out under the feature).
cargo test --locked -q -p adj-provenance-graph --features control-skip-v5 --test control
