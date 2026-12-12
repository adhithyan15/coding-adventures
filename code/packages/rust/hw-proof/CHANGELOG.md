# Changelog

All notable changes to the `hw-proof` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - issues #20800 and #20801

### Security
- Enumeration work budget: `limits::MAX_ENUM_WORK` = 2^30 units (64-lane words times AND nodes
  plus port bits plus one, plus 64 lanes of port bits, input bits and 8 when a native form is
  cross-checked). `enum_bits` bounded patterns but not time; a hostile netlist within 30
  input bits and with many AND nodes could stall `gen`/`check` for hours. Over the budget `prove`
  takes the SAT path only (a claim that needs enumeration is `HW10`) and `enumerate` refuses
  (`HW01`). Tests in `tests/enum_work.rs`.
- Two diagnostics echoed netlist port names raw (the native-form output-width refusal and the
  vacuous per-group control); both now go through `echo` like every other caller-controlled text.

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

### Review fixes, second round
- **Citations.** `gen` refuses every claim that carries an `inv` or a `reset` (HW10), unconditionally and before running it; the earlier rule ("the cited id must be a row of the receipt") was satisfied by the claim's own id or by any unrelated row. `Row::render` refuses such a row, and `rung_of` ranks it no higher than `tested`.
- **Cone digests** are structural (a Merkle hash with the operands of an AND sorted by hash; no node index). The rank-based digest reported an honest predicate as changed (HW10) when it shared a node with a mutated cell.
- **One reference for predicate stability.** `prove` takes the digests of the miter it solved and hands them to `first_kill` and `conj_controls` (new `reference` parameter; `control::predicate_digests` and `PredicateDigests` for stand-alone callers). The controls' own first-build references and the final rebuild are gone: a predicate restrictive on exactly the first and one later build no longer passes.
- **Graph checks in `Miter::build`** (all HW10): node order over every node the claim added (a foreign edge used as an operand used to panic in the encoder), the netlist's part of the graph unchanged (a closure could assign a different `Symbolic` through its reference), the free-variable count checked before any walk. `Symbolic::aig_mut` is now crate-private.
- **Forbidden words.** The literal scan decodes escapes and line continuations, joins neighbouring literals, and skips only `#[cfg(test)] mod` blocks; every suite calls the engine through wrappers that check the `Display` of each failure. Identifiers are matched on whole tokens (`labels::forbidden_word_in_id`), and the HW10 message no longer echoes the word.
- `solve::judge_checked` is crate-private; its test moved into `solve::tests`.
- `eval::machine_confirms` names its call site in the internal error; tests hand each of the three call sites a wrong netlist. Tests for the digest, the per-control comparison and the wiring kill the mutants that survived the previous round.
- Corrected stale text: a CNF above the checker's variable limit is HW04, not HW05.

### Third review round (L1-L6)
- `prove` refuses (HW10) a claim with separately written or native forms on a block above `enum_bits`; `Symbolic` replacement through `&mut Symbolic` is detected (HW10).
- `Row::render` enforces a grammar on every field; claim ids are validated at the top of `prove`; messages echo caller text escaped, capped and with forbidden words masked.
- The chip name is checked for forbidden words; an empty job list is HW10.
- Tests for the survivors of the reviewer's mutation run (shape rules, `cnf` digest, native cross-check on every port, clock bit, limit validation, predicate width, `witness none`, the `enum_bits` boundary, non-vacuity Unknown, extra lines after `end`).
- Docs: `cases`/`patterns` in `enumerate.rs`, the uncommitted note names `Machine`, README and VER18 14.2 say enumeration has no wall-clock budget (measured).

### Fourth review round (N1, N2)
- Port and group names reach messages through `echo()` (counterexample groups, native mismatch, output-shape and port-map messages), so a port named with a forbidden word is masked in HW03, HW08 and HW10.
- Tests kill the remaining mutants: the domain-identity check after a predicate closure, `needs_enumeration` ignoring separate forms, and `with_env_parts` not setting the flag.

### Divergences from VER18 (recorded in the spec)
- Control candidates are in cell-index order (HNLF has no cell names).
- M-invert uses the complement cell kind.
- An `Inv` that reads an input is also `HW10`.
- An AND-count budget on the miter gives `HW01`; a CNF over 2^20 variables gives `HW04` before solving (a limit of the checker).
- A step claim that uses `Inv` must cite `reset`; `gen` refuses every claim that cites an `inv` or a `reset` until those claim kinds exist.
- A forbidden word in an identifier is matched on whole tokens (split on `_ . / -`), not as a substring.
