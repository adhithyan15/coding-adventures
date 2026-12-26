## Unreleased - 2026-12-26 (nib-conformance: bool kind rows, #23700)

* Eight corpus rows (`issue23700-*`) compare the result of `!`, a `bool` const
  or a `bool` static with another `bool`. Before the front-end fix, seven of
  them gave the wrong result on the `vm` and `jit` columns.
* `defects.rs`: five of those rows fail on LLVM and are attributed to #22212
  (`==` / `!=` on `bool` operands).
* `spec-n5-comparisons-and-logic-02` now passes on LLVM, so its rule is gone.
* The conformance ledger and feature table are regenerated.
