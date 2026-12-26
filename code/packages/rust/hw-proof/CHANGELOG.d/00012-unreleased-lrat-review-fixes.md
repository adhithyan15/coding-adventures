### Fixed
- **LRAT work budget (review of the second checker).** `max_check_work` now applies to `lrat-check`'s own work
  count as well as `drat-check`'s: both accepted but LRAT work above the budget is the same `HW05` no verdict
  (DRAT is reported first when both are over). Stricter, never weaker; no receipt byte changes (the largest
  Ingot-4 CPU row uses 2.2M LRAT visits against 58M DRAT, far below the 2^31 ceiling).
- The CNF-size guard (`check_checker_size`) uses the smaller of the two checkers' `DEFAULT_MAX_VARS`.
- Docs: the `solve` table row says DRAT work; the common-mode limit (both checkers read the same
  `write_dimacs` text) is stated in `solve.rs` and the README.
### Added
- `tests/reader_differential.rs`: the two independently written DIMACS readers (`drat-check`, `lrat-check`)
  side by side on hand-written edge cases, a byte-mutation corpus (`lrat-check` is never the looser reader)
  and real certificates over eight respellings of each corpus formula (same clauses). Where they differ
  deliberately (a `%` trailer, a comment inside a clause, form feed or vertical tab as white space), `lrat-check`
  is the stricter one.
### Changed (polish round after the soundness re-review)
- `reader_differential.rs`: the "same clauses" claim now says what it detects (a misread that weakens the formula)
  and what it does not (one that strengthens it), plus a hand-made case: a tautology plus a lemma that would
  check only if the tautology were read as a unit; both checkers refuse it.
- `prove.rs`: a comment records why `lrat-check`'s 2^24 clause cap needs no matching `min` (unreachable under the
  2^20 variable cap for AIG-derived CNFs; if not, `lrat-check` rejects, failing closed). No behaviour change.
