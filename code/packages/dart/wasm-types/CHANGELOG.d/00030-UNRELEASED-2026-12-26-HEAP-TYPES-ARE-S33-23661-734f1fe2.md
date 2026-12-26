## Unreleased - 2026-12-26 - heap types are s33 (#23661)

Concrete reference types write the type index as a signed `s33` (index 64 is
`C0 00`, not `40`) and throw `RangeError` outside `0 .. 2^32-1`.
`nonNullArrayAny` encodes `0x64 0x6A`; it wrote `0x64 0x66`.

