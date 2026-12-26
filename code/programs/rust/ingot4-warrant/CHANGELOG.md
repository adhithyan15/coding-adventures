# Changelog

## 0.1.0

First version (#22229 slice 1).

- `warrant/ingot4-isa.warrant`: the Ingot-4 ISA as a Warrant `machine` in `profile machine`, at `W = 12`.
- SAT miter against `ingot4-isa` over one shared set of 137 input bits: 24 rows (all inputs, the 21 mnemonics,
  undefined bytes, halted), each `checked` with DRAT and LRAT certificates.
- Six sabotage controls, each SAT and replayed through the Warrant evaluator and the Rust model.
- `gen` and `check` with a byte-for-byte receipt, `receipts/isa-equiv.txt`. Neither takes a path.
- The receipt states its trust base, including the third-party crates inherited through `grammar-tools`
  (pending #22231). The receipt read is one open, checked on the handle, and capped.
