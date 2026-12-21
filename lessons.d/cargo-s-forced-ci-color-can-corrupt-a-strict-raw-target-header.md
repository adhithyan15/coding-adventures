---
category: CI & GitHub Actions
---

# Cargo's forced CI color can corrupt a strict raw target-header protocol

A hosted SafeX qualification run passed Cargo's test commands but failed its
captured-log verifier. The Rust setup action wrote `CARGO_TERM_COLOR=always`
when the job had left it unset, so Cargo prefixed `Running ...` target headings
with ANSI SGR sequences. The verifier intentionally matches a fixed raw target
header and did not recognize those lines.

For machine-parsed Cargo output, set `CARGO_TERM_COLOR=never` at job level and
require and record that exact value during preflight. Keep a regression fixture
with a colored target heading and require it to fail. Do not add generic ANSI
stripping: that would widen the accepted log protocol beyond the output Cargo
is expected to emit for the qualified run.
