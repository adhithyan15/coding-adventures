---
category: Repo policy / workflow reminders
---

# Locate an implementation with rg files before guessing its module filename

A read-only chronology query guessed `src/typed_pipeline.rs`, which does not exist in closurec. `rg --files` identified the actual files; `run_typed_pipeline` and `TypedPipelineRun` live in `src/run.rs`. Enumerate paths first, then search the observed file or the real source directory. The failed query did not modify the frozen reviewed checkout. Carry this pending lesson into the next unfrozen documentation checkpoint.

VER35an: root Cargo.toml/rust-toolchain.toml were guessed during a compatibility
scan, but the actual toolchain pin is in mise.toml and the workspace manifest
is under code/packages/rust. Limit production import searches to the observed
src/lib.rs; an incorrect generated-test exclusion otherwise floods the result
with validation-only std references.

The same discovery rule applies to verifier and documentation paths: the Rust
generated-module verifier lives in certificate.rs, and script documentation
is owned by subdirectories rather than an assumed code/scripts/README.md.
Use rg --files before reading either; a missing glob is not evidence of absence.
