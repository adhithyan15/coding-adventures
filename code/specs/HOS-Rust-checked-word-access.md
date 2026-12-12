# HOS-Rust-checked-word-access — checked 32-bit RAM word operations

## Scope

Add opt-in checked word read and write methods to Rust `core::MemoryController`.
The existing `read_word`, `write_word`, and `load_program` methods keep their
current signatures and behavior so existing simulator callers remain compatible.
This slice is only a flat byte array access API; it does not change pipeline,
core, store retirement, memory timing, or fault-selection behavior.

## Contract

The new methods accept the same signed `i64` byte address as the existing word
methods and report invalid access as a typed `MemoryWordAccessError`:

- negative address is rejected as a negative-address error;
- a nonnegative address not divisible by four is rejected as a misalignment;
- an address whose complete four-byte range is outside RAM is rejected as an
  out-of-bounds access;
- a valid word is encoded/decoded little-endian, with writes retaining the
  existing low-32-bit value behavior.

The entire address and range must be checked before reading or mutating bytes.
Invalid writes leave every byte unchanged. Bounds validation must not add an
untrusted address to the word width before proving the range; it must remain
safe for `i64::MAX` and on 32-bit hosts. An exact-end word at `memory_size - 4`
is valid; a word starting at `memory_size` is not.

## Compatibility and evidence

The checked methods are additive. Existing methods continue to allow their
current unaligned behavior and their legacy out-of-range sentinel/no-op behavior.
The Go checked precise-memory adapter uses aligned word accesses for its
RV32I load/store contract; this Rust API supplies a reusable checked flat-RAM
primitive, but does not claim to implement Go's precise pipeline semantics.

Tests cover all three error classes, atomic invalid writes, the exact final
word, little-endian bytes, representative wide signed addresses, and a bounded
matrix of aligned/unaligned/in-range/out-of-range addresses. The package's
existing Core tests must continue to pass. No precise Core/fault/store API is
part of this change.
