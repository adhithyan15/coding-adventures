## 0.1.0

- Initial Dart lane of the bignum-core identity: `BigInteger`
  (sign-magnitude, base-2^32 limbs), `BigRational`, `BigDecimal`,
  and `BigFloat`, ported rung-for-rung from the reference with the
  same canonical forms, error types, and display strings.
- Tests mirror the reference suite (all 107 unit + 13 integration
  tests), and add seeded property tests plus a hostile fuzz
  campaign differentially checked against Dart's `BigInt`.
