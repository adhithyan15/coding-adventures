# Changelog: `hnl-bricks-comb`

## 0.1.1

- **Security fix (#23056).** Every `*_module` builder (`half_adder`, `full_adder`, `ripple_adder`, `incrementer`,
`decrementer`, `subtractor`, `equal`, `is_zero`, `mux_tree`, `decoder`) now go
  through `NetlistBuilder::define_once`.  A module already under a name they use is reused only if
  it is the circuit they would have built; before, any body under that name was silently
  instantiated, and now it is `BuildError::ModuleExists`.  Netlists of genuine builds are unchanged.

## 0.1.0

Initial release: created by ING05 slice K2 (the crate split) by moving files out of
`hnl-builder`'s `datapath` module **whole, with no function edited**.  Only `use` paths changed
(`crate::builder::...` became `hnl_builder::...`).  Module names are pure functions of the
parameters and an HNLF identity is the SHA-256 of the flat file, so no netlist hash changed; the
Ingot-4 receipts, evidence and goldens are byte-identical.

- From `datapath/arith.rs`, `datapath/select.rs` and the `clog2`, `MAX_DECODER_BITS` and `MAX_PORTS` items of
  `datapath/mod.rs`.
- Tests moved from `hnl-builder`: `test_arith`, `test_select`.  New: `test_errors` (refusal paths, so per-crate coverage stays above 95%).
