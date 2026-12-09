## 0.1.1

- Security hardening (pre-release review findings, all verified by
  execution before and after the fix):
  - `BigDecimal.divRound`/`roundToScale` now reject over-ceiling
    target scales up front instead of materializing `10^e` first
    (same `StateError` the ceiling raised anyway, minus the
    hang/OOM).
  - Scale alignment (`add`/`sub`/comparison fallback) and
    `toRational` refuse gaps past `maxScale` (1M digits) with a
    `StateError` instead of running the quadratic materialization.
    Deliberate hardening beyond the reference, which budgets only
    parsing; see the README trust-boundary notes.
  - `BigInteger.parse`/`parseRadix` enforce a 100,000-digit budget
    (`ParseBigIntTooLong`, overridable per call via `maxDigits`);
    `BigRational.parse` forwards it per part.
  - Powers and shifts reject negative counts with a `StateError`
    instead of returning silent wrong values (negative exponents
    are unrepresentable in the reference's unsigned domains).
  - `BigRational.pow`/`tryPow` enforce the reference's `i32`
    exponent domain (replacing a wrapping `.abs()`), with exact
    `unsigned_abs` semantics inside it.
  - `BigDecimal.compareTo` short-circuits on sign, then decimal
    exponent, before aligning (pure optimization; the aligned
    fallback is unchanged).
- Residuals (documented, not fixed here): `BigDouble.toDecimal`
  internals share the alignment cost family; no `tryAdd`/`trySub`
  checked variants exist yet (callers catch `StateError`).
