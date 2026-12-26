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


### Fixed (polish round after the soundness re-review)

- A `c` comment line **inside** a multi-line proof step is now a syntax error
  (as in the formula reader); between steps it is still skipped. `cdcl-sat`'s
  LRAT writer never writes comments. Tests in `parse.rs` and `hostile.rs`.
- Docs: only the formula reader is a different design from `drat-check`'s; the
  proof reader keeps a line filter of the same shape. The deletion-cap comment
  states the real bound (ids plus one terminator per `d` line, so
  one-deletion-per-line proofs get `max_clauses` deletions). Title wording:
  "separately written".
- Kernel tests: hint clauses up to 12 literals and lemmas up to 8 in the
  explicit loops; fuzz clauses up to 10 and lemmas up to 7 literals. Two
  threshold mutants (open ignored only past 7 literals; a unit last hint read
  as a conflict only for lemmas of 6+ literals) are killed in a scratch copy.
  New case: a tautological hint clause is `Open` under a partial assignment
  (`HintNotUnit`).
