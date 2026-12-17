# coding_adventures_wasm_types

Core WebAssembly type and module data structures for Dart: the MVP
numeric types plus the full reference-types/GC type system (concrete
struct/func/array references, abstract hierarchy tops, bottom types),
struct/array composite types, tags, subtyping metadata (`TypeSubtyping`,
`TypeKind`), and the nominal-subtype chain query the text parser needs.

Deliberately not ported (validator/runtime territory, not parser
needs): `BlockType`, the `is_bottom_subtype_of`/`is_non_null_subtype_of`
lattice predicates, the `canonicalize_types` algorithm, and the budgeted
cross-module comparison. The canonical data shapes and the unbudgeted
equivalence comparison are included since the nominal-subtype chain
query takes them as a parameter.
