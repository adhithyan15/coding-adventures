## Unreleased - 2026-12-26 - heap types are s33 (#23661)

New `HeapType`, `AbstractHeapType` and `HeapTypeError` are the one codec for
heap types: a signed 33-bit LEB128 where a single negative byte
(`0x69..=0x74`) is abstract and a non-negative number is a type index.
`ValueType::encode` now writes concrete indices that way (index 64 is
`C0 00`, not `40`). The previously ignored s33 test runs.

