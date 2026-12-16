# brick-models

The independent reference models of the brick kit (ING05 2.7, slice K3).

A brick (a ripple adder, later a counter, a register file) is proved against a *model*: a short,
obviously-correct statement of what the brick must compute. If the model were written by
importing the builder that produces the netlist, a bug in the builder would be copied into the
model and the proof would agree with itself. This crate is therefore kept apart on purpose:

- it depends on `hw-proof` only (the `Spec` trait and the bit-vector domain), never on a builder
  crate (`hnl-builder`, `hnl-bricks-*`, ...);
- no model source mentions a builder name (checked by `brick-proofs conform`, reason
  `model-imports-builder`);
- the file list of `src/models/` equals the set of models imported by the proofs program
  (`model-files`).

## Layout

```
src/models/mod.rs            generated index, one `pub mod` per file (merge=union)
src/models/ripple_adder.rs   AdderModel { w, fault }, native(w), FILES
```

`AdderModel` states `sum = a + b + cin` in `w + 1` bits through a form that differs from the
builder's carry chain (`a - (0 - b) + cin`), so the SAT miter does not collapse. `Fault` selects
the two named sabotages (`CarryInInverted`, `CarryOutDropped`) used as engine controls.

## Quality gates

`cargo test`, `cargo clippy -D warnings`, `cargo doc -D warnings`, the capability analyzer
(`--dir`, `--check-module`, `--verify-cert effect_certificate.json`) and tarpaulin at 95%.
Evidence labels used by the receipts: tested, exhaustive, checked.
