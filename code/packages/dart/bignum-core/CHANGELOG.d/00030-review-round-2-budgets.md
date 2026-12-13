## 0.1.1

- Security review round 2 follow-ups (gaps in the round-1 cost
  budgets, found by re-review and verified by execution):
  - `checkedDivRound` and `roundToScale` now budget the
    materialized shift/drop (`10^shift`), not just the target
    scale: opposed-extreme operands could reach multi-million
    materializations behind a modest target. Same `StateError`
    and `maxScale` budget as alignment.
  - Decimal mantissa parsing documents that over-budget inputs
    surface as `ParseDecimalInvalidDigit` (fail-closed mapping
    kept from the integer parser's new budget).
- Residuals carried forward: `BigDouble.toDecimal` internals
  share the alignment cost family (no bounded variant);
  decimal/rational arithmetic has no `tryAdd`/`trySub` checked
  variants (callers catch `StateError`).
