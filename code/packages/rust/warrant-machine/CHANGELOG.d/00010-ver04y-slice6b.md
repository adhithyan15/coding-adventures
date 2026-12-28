### Added (VER04y slice 6b, the warrant-machine glue)

- `discharge`: a `refines` claim between two Warrant machines, to evidence rows (`inv/base`,
  `inv/step`, `init`, `refine`) at rung `checked`, or to one diagnostic (W0812, W0813, W0818,
  W0819, W0820, W0821; parser and checker codes pass through).
- `DomainBackend` (the slice 5 blaster over hw-proof's `BvDomain`), `WarrantSystem` (the blasted
  machine with `Sabotaged` and graph-edit controls), and the evaluator as second witness.
- `warrant-machine gen|check <doc.warrant>`: the receipt beside the document, reproduced byte
  for byte, with every file access behind `DocumentStore`.
