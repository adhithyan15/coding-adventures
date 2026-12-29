## Unreleased — Locals and u32 operations

- Execute `LOCAL_GET`/`LOCAL_SET` and the `u32` operations. Eight locals live beside the stack; they reset when a run starts at instruction 0 and on `reset_vm`, and persist across background slices. Integer operands zero-extend `u8`/`u16`/`u32`; other types raise `TypeMismatch`. Shifts take their count modulo 32.
