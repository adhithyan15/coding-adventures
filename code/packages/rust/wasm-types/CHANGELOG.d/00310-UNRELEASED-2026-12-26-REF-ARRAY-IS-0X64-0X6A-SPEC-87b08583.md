## Unreleased - 2026-12-26 - (ref array) is 0x64 0x6A; spec transcription tests

`ValueType::NonNullArrayAny.encode()` returned `[0x64, 0x66]`; the Core
Specification's `array` heap type is `0x6A`. Nothing decoded the old byte.

New `tests/spec_transcription.rs` (LANG110 SM20a) checks the shared tables
against values copied by hand from the specification, including the LEB128
examples of §5.2.2. One deviation is recorded as an ignored test: concrete
type indices are written as unsigned LEB128 where the specification says s33.

