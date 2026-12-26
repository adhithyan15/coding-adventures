## Unreleased - 2026-12-26 - ref.null none is 0xD0 0x71 (#23661)

Emitted modules changed: typed nulls were `0xD0 0x0F`, which names no heap
type (it reads as type index 15). They are now `0xD0 0x71`, through the
`wasm-module-encoder` fix.

