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

### Fixed (independent soundness review, round 1)

- **Kernel tests** (`tests/kernel.rs`): two hand-made unsound mutants of
  `check.rs` survived the whole suite (a clause longer than three literals
  with two unassigned literals read as unit; a last hint that is unit read as
  the conflict). New explicit contract cases (every pair of unassigned
  positions in clauses of 3 to 7 literals; hint lists ending on a unit for
  lemmas of 1 to 4 literals) and a deterministic guided differential fuzz
  (hint chains from an in-test evaluator, near-miss mutations, verdict
  differential, brute-force model oracle) kill both mutants, each part alone.
  `tests/soundness.rs` is documented as a smoke test.
- **DIMACS reader rewritten** as a single-pass byte tokenizer with its own
  grammar and messages (it had been a transliteration of `drat-check`'s).
  Stricter: the `p cnf V C` header must be the first non-comment content and
  alone on its line; comments only before the header and between complete
  clauses; no `%` end-of-input convention; exactly `C` clauses; white space is
  exactly space, tab, CR, LF. Compared with `drat-check`'s reader in
  `hw-proof/tests/reader_differential.rs`.
- **Any step after the empty clause is rejected** (`Rejection::StepAfterEmptyClause`),
  deletions included.
- **Deletion entries are capped** (twice `max_clauses`), so hostile `d 0` lines
  cannot grow the step list without bound.
- Wording: the kernel and readers are written independently; the shared
  formula text from `cdcl_sat::write_dimacs` is a common-mode input (stated as
  a remaining limit). `Accepted` documents "a refutation of the formula as read".

