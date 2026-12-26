## Unreleased - 2026-12-26 - decode heap types as s33 and fix the ref.null byte map (#23661)

Blocktype, `select`, `ref.null`, `ref.test`, `ref.cast` and `br_on_cast`
immediates go through `wasm_types::HeapType`, and unknown bytes are errors.
`ref.null` mapped `0x0F` to `anyref`; `0x0F` is type index 15, and `any` is
`0x6E`. `select` result types also accept `0x6D`, `0x6B` and `0x6A`.

