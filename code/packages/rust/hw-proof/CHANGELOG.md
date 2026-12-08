# Changelog

All notable changes to the `hw-proof` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - issues #20800 and #20801

### Added
- `BvDomain` with a `Concrete` (64 lanes) and a `Symbolic` (bit-blaster AIG) implementation.
- `comb-equiv` and `step-equiv` claims with optional `Env` (structurally checked: `HW10` if it reads state) and `Inv`.
- The miter built from the transition's own edges; one CNF per obligation; `cdcl-sat` under a conflict budget with DRAT; `drat-check` under `Limits::default()`, never raised.
- The fail-closed outcome table: HW03 counterexample (replayed), HW04 bad or missing DRAT, HW05 no verdict.
- Exhaustive enumeration (`domain: full`) and a calibration where enumeration and SAT must agree (HW08).
- Sabotage controls (M-sibling, M-invert, M-stuck on the netlist; M-spec per compared group), each required to be SAT and to replay (HW06); non-vacuity (HW07).
- Receipts: `gen` and `check` with byte equality (HW09), labels without forbidden words, rungs no higher than `Checked`/`Exhaustive`.
- `Limits` carrying the budgets of VER18 11.1; limits above the route budget are refused.
- Capability analyzer plumbing, BUILD files, and the effect certificate.

### Review fixes (Fable review of slice 1)
- A `domain: full` row is emitted only when the claim has a native form; restricted rows report the live case count.
- `gen` refuses any claim whose cited `inv` or `reset` is not a row of the same receipt (HW10); with no `invariant` or `reset` kinds yet, that is every claim using an `Inv`.
- Ids are `[A-Za-z0-9_./-]`, not only dashes, with no forbidden words (HW10); the `domain` field is `[A-Za-z0-9_./:+-]`. The HW10 message no longer says "proved". A test scans every string literal of the library for forbidden words.
- A foreign-AIG edge, or a specification that adds free variables, is HW10 instead of a panic or a debug assertion.
- Every SAT counterexample and control model is replayed on `hnl_flat::Machine` as well as the AIG evaluator.
- Constraint cones are digested by rank and compared across builds (HW10 on drift); `Claim::with_env_parts` writes the two forms separately.
- HW04/HW05 follow VER18 6.5: a checker limit is HW04, the `check_work` budget is HW05.
- Tests killing two mutants: the control-calibration probe rule (7.4) and the non-vacuity `Aig::eval` replay (6.4).

### Divergences from VER18 (recorded in the spec)
- Control candidates are in cell-index order (HNLF has no cell names).
- M-invert uses the complement cell kind.
- An `Inv` that reads an input is also `HW10`.
- An AND-count budget on the miter gives `HW01`; a CNF over 2^20 variables gives `HW05` before solving.
- A step claim that uses `Inv` must cite `reset`.
