---
category: Testing & coverage
---

# Tarpaulin's Auto engine can rebuild dependencies under a different coverage flag set

An earlier Tarpaulin run left dependency fingerprints built with
`--cfg=tarpaulin -Cinstrument-coverage`. A later run omitted `--engine` and
Tarpaulin's `Auto` selection used the Ptrace backend, producing fingerprints
with `--cfg=tarpaulin -Clink-dead-code` instead. Cargo therefore rebuilt
`memchr`, `serde`, `regex`, and other unchanged dependencies into a second
variant, consuming disk before any tests ran.

Before reusing a populated target, inspect existing Cargo fingerprint JSON and
the run log for the effective engine and rustflags. If the artifacts came from
LLVM, pass `--engine Llvm` explicitly and keep the same target, toolchain,
profile, and output settings; do not rely on `Auto` to select the same backend.
Use `--skip-clean` when preserving prior artifacts, and enforce a live target
growth and free-space stop before starting a large instrumented cohort. A log
that shows LLVM profile files proves that cohort used LLVM, but does not
recover an omitted historical command line; record that distinction rather
than inventing old argv.
