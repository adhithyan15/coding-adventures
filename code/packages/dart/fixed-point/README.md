# coding_adventures_fixed_point (Dart)

Deterministic signed Q16.16 arithmetic over the complete
`i32` raw domain: a raw value denotes the exact rational
`raw / 65_536` with no floating point anywhere. The Dart
lane of the Rust `fixed-point` crate.

```dart
final a = Q16.fromRaw(65536); // 1.0
final b = checkedMul(a, a, RoundingMode.nearestEven);
```

## API

- [Q16] — one raw value (`fromRaw`, `raw`).
- [RoundingMode] — towardZero/floor/ceil/nearestEven.
- [fromInteger]/[checkedAdd]/[checkedSub]/
  [checkedMul]/[checkedDiv]/[toInteger] — exact operations
  (throw [Q16Error] on overflow or division by zero).
- [saturatingAdd]/[saturatingSub]/[saturatingMul]/
  [saturatingDiv] — clamping operations ([SaturatingResult]
  with the `overflowed` flag; division by zero still
  throws).
- [Q16Error] (overflow/divisionByZero) — thrown on
  failure, mirroring the reference's `Result`.
- [PureCapabilities] — the pure-computation witness token.

Porting notes: [BigInt] intermediates mirror the
reference `i128` arithmetic exactly (truncating `~/` plus
sign-of-dividend `remainder` — Dart's `%` takes the
divisor's sign and would diverge on negatives); the error
rendering carries the reference's `{:?}` spelling (the
reference type has no `Display`); raw values outside `i32`
throw [ArgumentError], while integers outside the Q16 range
flow to [Q16Error.overflow] through the same range check;
the versioned `cases.json` corpus is vendored under
`test/fixtures` and replayed with an independent oracle
(the Warrant model, SAT proofs, and repository PBT/fuzz
harnesses are not ported).
