## Unreleased - 2026-12-26 - V8 oracle for Wasm modules

New tests hand every module of the `lang_matrix` Wasm column and of
`op_conformance` to `WebAssembly.validate` in Node and require no rejection
(#23711). `tests/v8_oracle_controls.rs` checks that the oracle can reject and
reports a missing `node` as not-run. No shipped code changes.
