# Changelog: `hnl-bricks-mem`

## 0.1.0

Initial release: created by ING05 slice K2 (the crate split) by moving files out of
`hnl-builder`'s `datapath` module **whole, with no function edited**.  Only `use` paths changed
(`crate::builder::...` became `hnl_builder::...`).  Module names are pure functions of the
parameters and an HNLF identity is the SHA-256 of the flat file, so no netlist hash changed; the
Ingot-4 receipts, evidence and goldens are byte-identical.

- From `datapath/seq.rs`; depends on `hnl-bricks-comb`.
- Tests moved from `hnl-builder`: `test_seq`, `test_props`, `test_integration`, `hostile_arith`, `hostile_fuzz`,
  `hostile_release`, the examples `cell_counts` and `worst_case`, and the datapath-using tests split out of
  `hostile_input`, `hostile_resource` and `test_branches`.  New: `test_feedback` (the incrementer form of
  `hnl-builder`'s feedback test).
