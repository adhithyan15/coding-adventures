### Added
- **A second, independent proof check (VER11 section 8; slice 1 of #22225).** `solve_cnf` asks the solver for
  an LRAT certificate next to the DRAT one (`SolveOut::lrat`), and `solve::judge` runs `lrat-check`
  (new dependency, no shared code with `drat-check`) on it under its default limits. **Both checkers must
  accept.** A disagreement, either way round, an LRAT that is rejected, over its limits or missing is HW04.
  `Evidence::lrat_work` reports the second checker's work.
- Tests: `outcomes::a_tampered_lrat_is_rejected_with_hw04_even_when_the_drat_is_fine` (corrupted hint,
  dropped empty clause, garbage, missing), `solve::tests::the_two_checkers_must_agree`, an LRAT for a
  different formula.
### Changed
- `solve::SolveOut` gains a field and `judge_checked` takes the second result; `Code::Hw04`'s description now
  says DRAT or LRAT. No receipt byte, certificate id or label changes. The assumption `tcb.drat.checker-correct`
  stays open: two checkers written in this repository are one more look, not an external vote.
