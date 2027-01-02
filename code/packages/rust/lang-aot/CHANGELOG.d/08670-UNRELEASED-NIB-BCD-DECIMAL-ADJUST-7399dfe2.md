## Unreleased - 2026-12-26 (nib: `bcd` arithmetic is decimal, #21473)

* New `tests/nib_bcd_decimal.rs`: all 100 digit pairs for `bcd +` and `bcd +?`
  against `nib-semantics` on the VM and WASM, and the #21473 reproducers on
  every column the host can run.
* Conformance ledger regenerated: the `bcd` `wrong-result` cells are gone. The
  `#21473` rule is removed from `defects.rs`, and the BEAM scratch-register
  wording of the register limit is now attributed to #21505.

