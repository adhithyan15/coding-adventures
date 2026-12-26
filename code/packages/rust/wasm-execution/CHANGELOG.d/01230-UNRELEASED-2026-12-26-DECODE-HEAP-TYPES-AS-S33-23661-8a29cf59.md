## Unreleased - 2026-12-26 - decode heap types as s33 (#23661)

`ref.null`, `ref.test`, `ref.cast`, `br_on_cast` and blocktypes decode `s33`.
`GcOp` carries `heap_type`/`source_heap_type` (the shared
`wasm_types::HeapType`) instead of a tag byte stored as a type index, so
type indices 105..=116 are no longer mistaken for abstract types. Blocktypes
are carried as their `s33` value, so a type index such as 112 is no longer
read as `funcref`.

