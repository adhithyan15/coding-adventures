## 0.1.0

- Initial Dart lane of the base64 crate: `Alphabet` (4 RFC 4648
  variants) with reverse tables, `encode` / `encodeInto` / `decode`
  transcribed rung-for-rung (`lib/src/base64.dart`), and a
  `DecodeError` vocabulary (`InvalidByte`, `InvalidLength`,
  `InvalidPadding`, `NonCanonical`) with byte-exact `Display` mirrors
  and `Debug` struct spellings. Strict like the reference: unknown
  bytes, wrong/missing padding, `% 4 == 1` lengths, and nonzero
  discarded bits all fail closed with offsets.
- Tests mirror the reference suite (all 16 tests, incl. the RFC 4648
  §10 vectors and the 0..1024 × 4-alphabet round-trip), 7
  port-specific tests (exact spellings, value semantics, UTF-8 byte
  offsets, surrogate fail-closed, snapshots), 5 seeded property tests
  over the in-lane `pbt` package, and a 2,000-iteration hostile fuzz
  campaign over the in-lane `fuzz` package; 100% line and function
  coverage (two provably unreachable defensive arms excluded with
  proofs).
