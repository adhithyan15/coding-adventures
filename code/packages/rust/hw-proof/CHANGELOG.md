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

### Divergences from VER18 (recorded in the spec)
- Control candidates are in cell-index order (HNLF has no cell names).
- M-invert uses the complement cell kind.
- An `Inv` that reads an input is also `HW10`.
- An AND-count budget on the miter gives `HW01`; a CNF over 2^20 variables gives `HW05` before solving.
- A step claim that uses `Inv` must cite `reset`.
