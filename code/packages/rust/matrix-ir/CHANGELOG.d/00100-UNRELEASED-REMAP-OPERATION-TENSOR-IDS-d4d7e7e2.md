### Unreleased — Remap operation tensor IDs

- Add fallible remapping for the tensor operands and result across the MatrixIR
  op set. A dense lookup preserves reference order and repeated IDs. Missing
  entries report the first unresolved old ID.
- Preserve operation attributes, literal-table indexes and the wire format.
