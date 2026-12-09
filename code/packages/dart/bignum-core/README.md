# coding_adventures_bignum_core (Dart)

Arbitrary-precision arithmetic from scratch. The Dart lane of the Rust
`bignum-core` crate — a sign-magnitude `BigInteger` core plus the exact
`BigRational` and `BigDecimal` rungs and the correctly-rounded `BigDouble`
float, ported rung-for-rung with the same canonical forms, error types,
and display strings.

```dart
import 'package:coding_adventures_bignum_core/bignum_core.dart';

final big = BigInteger.fromInt(2).pow(128);
print(big); // 340282366920938463463374607431768211456
print(BigRational.fromInts(1, 3).add(BigRational.fromInts(1, 6))); // 1/2
print(BigDecimal.parse('0.1').add(BigDecimal.parse('0.2'))); // 0.3
print(BigDouble.fromInt(2).sqrt(60, RoundingMode.halfEven).toDecimal());
// 1.414213562373095048801688724209698078569...
```

## API

- `BigInteger`: `zero`/`one`/`fromInt`/`fromBigInt`, `add`/`sub`/`mul`/
  `divRem`/`div`/`rem` (truncating, remainder takes the dividend's sign),
  `pow`/`tryPow`, `gcd`, Lean-`Nat` bitwise ops (`and`/`or`/`xor`/`shl`/
  `tryShl`/`shr`/`log2`), `parse`/`parseRadix`/`toStringRadix`, queries
  (`isZero`, `signum`, `bitLen`, `numLimbs`), and the `+ - * ~/ %`
  operators (unary `-` too). `%` is the truncating remainder, exactly
  like the reference — deliberately unlike Dart `int`'s `%`.
- `BigRational`: `zero`/`one`/factories/`checkedNew`, exact `+ - * /`
  (the operator is exact division), `pow`/`tryPow` with signed exponents,
  `recip`/`checkedRecip`, `toDouble`, `parse`.
- `BigDecimal`: `(mantissa, scale)` decimals with `maxScale` budgets,
  exact `+ - *`/`pow`, `divRound`/`roundToScale` under `RoundingMode`,
  `toRational`/`fromRationalExact`, `toDouble`, `parse`.
- `BigDouble`: `mantissa × 2^exponent` at a carried precision, with
  correctly-rounded `add`/`sub`/`mul`/`div`/`sqrt`, `toDecimal`/
  `toDouble`, ordering by real value, and `fromDouble`/`fromRational`.
- Errors: `Result`-typed failures throw (`ParseBigIntError`,
  `PowTooLargeError`, `BitwiseError`, `ParseRatioError`,
  `ParseDecimalError` — each carrying the reference `Display` text);
  reference panics throw `StateError` with the exact panic text.

## Deliberate divergences from the reference

- Wide integers arrive as `BigInt` (`fromBigInt`, `BigRational.fromBigInt`,
  `BigDecimal.fromBigInt`) covering the reference's `u64`/`u128`/`i128`
  constructors; Dart `int` is 64-bit signed.
- `u64` size projections (`PowTooLargeError`, `tryShl`) saturate at the
  maximum `int` rather than `u64::MAX`; everyday magnitudes are exact.
- The reference's `usize`-exhaustion shift error is unrepresentable: a
  Dart shift count is already an `int`, so the limb count always fits.
- Dart has no separate debug representation, so the `BigInteger(-123)`-style
  `Debug` forms are not mirrored; `toString` is the everyday form.
- `internalScaleLimit` is exported as documented test support (mirrors the
  in-crate access the reference tests enjoy).

## Trust boundaries (DoS budgets)

Horner parsing and scale alignment are quadratic, so this lane
budgets them where the reference does not (fail-closed
`StateError`s, all covered by `test/security_test.dart`):

- `BigInteger.parse`/`parseRadix` accept at most
  `defaultMaxParseDigits` (100,000) digits per call
  (`ParseBigIntTooLong` past it, overridable via `maxDigits`);
  `BigRational.parse` applies the same budget per part.
- `BigDecimal` addition, subtraction, and `toRational` refuse
  scale gaps past `maxScale` (1M digits) instead of
  materializing `10^gap`; comparison short-circuits on sign and
  decimal exponent first and only aligns on equal exponents.
- `divRound`/`roundToScale` reject over-ceiling target scales
  before doing any arithmetic.

Untrusted input should still prefer the `tryPow`/`tryShl` checked
forms (and modest `maxDigits`) the way the reference directs;
bare `pow`/`mul` on caller-held giants cost proportionally to
what the caller already holds.

## Validation

- **Unit** (`test/big_integer_test.dart`, `test/bitwise_test.dart`,
  `test/rational_test.dart`, `test/decimal_test.dart`,
  `test/float_test.dart`): all 120 reference tests, mirrored
  test-for-test — including the Python-oracle pins, the 40k-case f64
  bit-for-bit differential, and the `i128`/`BigInt` differentials.
- **Char-debug oracle** (`test/char_debug_test.dart`): the parse-error
  display verified byte-identical to Rust `{:?}` over all 256 byte values
  against the vendored `test/fixtures/char_debug_oracle.txt`
  (`tool/regen_char_oracle.dart` regenerates it with `rustc`).
- **Property** (`test/properties_test.dart`): 9 seeded properties over the
  in-lane `pbt` package — integer/rational/decimal arithmetic against
  `BigInt` oracles, radix round-trips, hardware-double agreement,
  typed-only parse failures.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration hostile campaign over
  the in-lane `fuzz` package; only the typed parse errors escape, and
  every parse is deterministic and display-round-trips.
- **Security** (`test/security_test.dart`): regression pins for the
  pre-release review — fail-fast scale guards, unsigned-domain
  enforcement, the comparison short-circuit, and both cost budgets.
- **Coverage**: 98.4% lines, 96.7% branches, 100% functions
  (remainder: provably-dead defensive arms kept for reference
  fidelity, plus one intentionally-unreachable retry cap).
