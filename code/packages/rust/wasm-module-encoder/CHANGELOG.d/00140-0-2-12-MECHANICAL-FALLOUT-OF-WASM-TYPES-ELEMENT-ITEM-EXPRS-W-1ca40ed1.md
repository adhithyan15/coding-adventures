- 0.2.12 (mechanical fallout of `wasm_types::Element::item_exprs`, W38
  slice 0 -- `code/specs/W38-wasm-gc-array-bulk-ops.md` Correction 2, see
  `wasm-types`'s own CHANGELOG for the full root-cause writeup): this
  crate's own `Element` construction sites are all test-only fixtures
  exercising `encode_element` directly; each now sets `item_exprs: vec![]`
  to keep compiling against `Element`'s new field. No behavior change in
  this crate.

