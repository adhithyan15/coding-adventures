# Changelog — `lrat-check`

## 0.1.0 — Unreleased

### Added

- First release (VER11 part 3, slice 1 of assurance issue #22225): an LRAT
  checker for SAT proofs, written independently of `drat-check` (no
  dependency, no shared code). Strict DIMACS and LRAT readers over bytes,
  hinted-RUP checking (each hint unit or falsified, the last falsified),
  deletion, ids strictly increasing above the formula's clause count, and the
  empty clause as the only accepted end.
- RAT (negative) hints are refused with their own error; only RUP is
  supported.
- Limits: variable cap (2^20 default, 2^30 hard), clause cap (2^24), work
  budget (2^32 literal visits). Exhaustion only rejects.
- Tests: contract (one per rule), hostile input (truncation at every byte,
  single-byte corruption, huge numbers, non-UTF-8, duplicate ids, hints to
  deleted clauses, missing terminators, a slow-proof budget), soundness
  (random fake proofs against satisfiable formulas).
