## Unreleased - 2026-12-26 (nib-conformance: bool kind rows, #23700)

* Eight corpus rows (`issue23700-*`) compare the result of `!`, a `bool` const
  or a `bool` static with another `bool`. Before the front-end fix, seven of
  them gave the wrong result on the `vm` and `jit` columns.
* `defects.rs`: the LLVM cells of those rows, and one WASM cell, are attributed
  to #22212 (`==` / `!=` on `bool` operands).
* The conformance ledger and feature table are regenerated.
