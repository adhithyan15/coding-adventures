# Changelog: `hnl-bricks-mem`

## Unreleased (F8 slice 1)

- Dropped the unused `serde_json` dev-dependency (the closure of the kit no
  longer contains `serde`).

## 0.1.1

- **Fix: the release envelope test could run another crate's binary.**  The example
  `worst_case` is renamed `bricks_mem_worst_case`.  Every workspace package writes its
  examples into the one shared `<target>/release/examples/` directory, and three other
  crates (`gate-netlist-format`, `hnl-aig`, `hnl-flat`) also had an example called
  `worst_case`.  `tests/hostile_release.rs` runs the example by path, so on a CI shard
  that tested `hnl-aig` alongside this crate it ran `hnl-aig`'s binary.  That binary
  printed nothing for this crate's shape names, and three tests failed with
  "bad output".  The BUILD files, the README, the example's usage text (which still
  said `-p hnl-builder`) and the test are updated.  No library code changed.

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
