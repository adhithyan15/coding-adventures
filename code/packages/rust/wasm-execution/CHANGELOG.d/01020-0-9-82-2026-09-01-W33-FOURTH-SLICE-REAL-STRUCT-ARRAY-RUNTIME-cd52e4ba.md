## [0.9.82] - 2026-09-01 (W33 fourth slice — real struct/array runtime semantics)

Implements actual execution for every new struct/array opcode
`wasm-wast-parser` can now emit: `struct.new_default`/`struct.get_s`/
`struct.get_u` and the whole `array.*` family (`array.new`/
`array.new_default`/`array.new_fixed`/`array.get`/`array.get_s`/
`array.get_u`/`array.set`/`array.len`).

- `GcObject` (`Struct(GcStruct) | Array(GcArray)`) unifies the GC heap
  — `gc_heap` is now `Vec<Option<GcObject>>` instead of
  `Vec<Option<GcStruct>>`, so a `WasmValue::Ref(Some(handle))` stays an
  unambiguous single-heap index regardless of object kind, and the
  existing mark-sweep collector needs only one small generic change
  (`GcObject::children()`) to trace cross-references either direction.
- Packed (`i8`/`i16`) field/element semantics need NO changes to
  `struct.new`/`struct.set`/`array.new`/`array.set` at all — masking
  purely at READ time (`get_s`/`get_u`) is sufficient and simpler,
  verified byte-for-byte against `struct.wast`'s own "Packed field
  instructions" module.
- Two new per-type-index side tables (`struct_field_storage`,
  `array_element_storage`) feed `struct.new_default`/`array.new_default`'s
  per-field/element TYPE-correct zero value and the packed extension
  width.
- `array.new`/`array.new_default`'s length (an operand-stack i32) is
  capped at `MAX_ARRAY_ALLOC` (1,000,000) BEFORE any `Vec` allocates —
  real defense-in-depth independent of `wasm-validator`'s own
  compile-time guard.
- `evaluate_const_expr_gc` (a new superset of `evaluate_const_expr`,
  which stays a thin wrapper with empty GC tables — avoids widening a
  ~28-call-site signature) adds the same five constant instructions to
  the RUNTIME const-expr evaluator used at instantiation.
- `gc_heap` now persists across separate top-level calls (threaded
  through `WasmExecutionEngine`/`WasmEngineState` exactly like
  `v128_heap` already is) — needed because a GLOBAL initializer's
  `struct.new` must survive into a LATER, separate call that reads it
  back via `global.get` (`struct.wast`'s own "Packed field
  instructions" module does exactly this).
- `DecodedOperand::Gc`/`GcOp` gained a fourth `extra` field for
  `array.new_fixed`'s literal element-count immediate.

38 new unit tests. All 572 lib tests plus every integration test suite
in this crate pass — zero regressions to the pre-existing
`struct.new`/`get`/`set` path or the McCarthy Lisp/LANG77 backend.

