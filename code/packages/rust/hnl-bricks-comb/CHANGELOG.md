# Changelog: `hnl-bricks-comb`

## Unreleased (F8 slice 1)

- Dropped the unused `serde_json` dev-dependency (the closure of the kit no
  longer contains `serde`).

## 0.1.0

Initial release: created by ING05 slice K2 (the crate split) by moving files out of
`hnl-builder`'s `datapath` module **whole, with no function edited**.  Only `use` paths changed
(`crate::builder::...` became `hnl_builder::...`).  Module names are pure functions of the
parameters and an HNLF identity is the SHA-256 of the flat file, so no netlist hash changed; the
Ingot-4 receipts, evidence and goldens are byte-identical.

- From `datapath/arith.rs`, `datapath/select.rs` and the `clog2`, `MAX_DECODER_BITS` and `MAX_PORTS` items of
  `datapath/mod.rs`.
- Tests moved from `hnl-builder`: `test_arith`, `test_select`.  New: `test_errors` (refusal paths, so per-crate coverage stays above 95%).
