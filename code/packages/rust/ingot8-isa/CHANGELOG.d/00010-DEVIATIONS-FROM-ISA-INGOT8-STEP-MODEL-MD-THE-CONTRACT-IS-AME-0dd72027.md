### Deviations from `ISA-ingot8-step-model.md` (the contract is amended in the same commit)

- The contract says `step` is written once over `hw_proof::BvDomain` and `State<V>` is generic.
  I8-04a is the model part only and `step` is a scalar `match`, as ING07 section 9.1 says ("own
  `match`"); the `BvDomain` form is I8-04b.
- `concrete` offers a many-cases-per-call loop, not bit-slicing (see above).
