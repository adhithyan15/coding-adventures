# Changelog

## 0.1.0

GPU00 slice G1-12 (#21675).

- `warrant/ingotg1-lane.warrant`: one lane of Ingot-G1 as a Warrant `profile machine` document.
- One miter (through `hw-proof`'s refine driver over a transition system lowered from the
  document) checks it equal to `ingotg1-isa`'s lane model for all states and inputs; rows `init`
  and `refine`, both `checked`, committed in `receipts/machine.txt` with `gen` / `check`.
- Nine sabotage controls, each with a counterexample that replays.
- GPU00 obligation P9 (netlist refinement) is recorded `pending`; see the README.
