## Unreleased — #22812 — the mandatory IIR verifier

- **New `verify` module: the mandatory IIR verifier** (LANG107 §2, #22812). `verify`, `verify_with` and `verify_portable` check rules V01 to V25 and return typed `VerifyError`s with stable codes; a `VerifiedModule<Portable>` can only be made by passing them. No consumer calls it yet.
- **New `op_registry::STRUCTURAL_OPS`**: the shapes of the ops that are not `STANDARD_OPS` rows (control flow, calls, memory, heap, closures, exceptions, concurrency), with `DestRule` and `OperandKind`.
- **`is_known_op` accepts `mov`, `alloc_bytes`, `load_byte`, `store_byte`, `gc_alloc`, `gc_field_load`, `gc_field_store` and `gc_collect`** (#22834), which `vm-core` already ran.
- **`CONCRETE_TYPES` includes `u4`** (#22835), so the profiler no longer samples `u4` instructions.
- **New `MAX_FRAME_REGISTERS`**: the one definition of the 2^16 frame limit, used by `vm-core`, the deserialiser and the verifier.

