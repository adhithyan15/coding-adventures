# hw-proof

The chip-generic hardware-proof engine of VER18 (`code/specs/VER18-hardware-proofs.md`; issues
#20800 and #20801). It turns "this netlist implements that specification" into a SAT question
and keeps the discipline that makes the answer evidence. It is a **library only and contains no
chip names**: a chip is a sibling program that supplies netlists, specifications and claim ids.

**Slice 1** (this version, 0.1.0) implements `comb-equiv` (VER18 5.1) and `step-equiv` (5.2),
with the enumeration, sabotage controls, non-vacuity check and receipts around them.

## Where it sits in the stack

```text
  hnl-flat FlatNetlist --hnl-aig--> CutAig          spec written once against BvDomain
                                      |                       |
                                      +-----------+-----------+
                                                  v
   bit-blaster (Aig, Tseitin) -> cdcl-sat (conflict budget, DRAT) -> drat-check (default limits)
   hw-proof: domain, claim, eval, miter, solve, enumerate, mutate, control, prove, receipt
```

It depends on `hnl-flat`, `hnl-aig`, `bit-blaster`, `cdcl-sat`, `drat-check` and
`coding_adventures_sha256`. It has no I/O and no unsafe code (`#![forbid(unsafe_code)]`).

## How a claim is proved

1. The netlist is imported to a cut AIG (`hnl-aig`); the shape of the claim is checked.
2. A **miter** is built from the transition's own output and next-state edges. `Env` and `Inv`
   are unit-asserted constraints (no solver assumptions). An `Env` that reads state, or an
   `Inv` that reads an input, is `HW10`.
3. **Non-vacuity** (6.4): the constraints alone must be satisfiable and their model must replay.
4. One CNF, `cdcl-sat` under a conflict budget with a DRAT proof, `drat-check` under
   `drat_check::Limits::default()`, which is never raised. UNSAT with an accepted DRAT is the
   only pass. A SAT model is decoded and replayed on the concrete side; a model that does not
   replay is an internal error, never a verdict.
5. When the design has at most `enum_bits` AIG input bits, **every** input pattern is
   enumerated 64 at a time (`domain: full`) and enumeration must agree with SAT (calibration).
6. **Sabotage controls** (7): a one-edit mutation of the netlist (or a flipped specification
   group) must come back SAT *and* replay, for the claim and for each compared group. A control
   that comes back UNSAT fails the run (`HW06`).
7. Receipts (8.2) are produced by `gen` and verified by `check` byte for byte (`HW09`).

## Usage

```rust
use hw_proof::{prove, BvDomain, Claim, Limits, Spec, SpecIo, SpecOut};

struct Mux;
impl Spec for Mux {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let y = d.mux(&io.inputs[2], &io.inputs[1], &io.inputs[0]);
        SpecOut { outputs: vec![y], next: None }
    }
}
// let report = prove(&Claim::comb("gate/chip/mux", "mux spec v1", &Mux), &net, &Limits::default())?;
// report.rows: gate/chip/mux/miter (checked) and gate/chip/mux/exhaustive (domain: full)
```

`Claim::step` takes a `Spec` whose `SpecOut::next` is the successor state; `with_env`,
`with_inv` and `with_native` add the environment, the invariant and a native-integer
cross-check. `gen(chip, &limits, &jobs)` renders a receipt and `check(chip, &limits, &jobs,
&text)` regenerates it and compares byte for byte.

## Outcomes

| Outcome | Code | Where it comes from | Test |
|---|---|---|---|
| holds (UNSAT, DRAT accepted) | none | `solve::judge` | `comb::a_four_bit_adder_holds_...` |
| counterexample (SAT, replayed) | HW03 | `prove::replayed_counterexample` | `comb` (mutated adder, transposed mux) |
| DRAT rejected or absent | HW04 | `solve::judge` | `outcomes::a_tampered_drat_is_rejected_with_hw04`, `solve::tests` |
| no verdict (budget, checker limits, CNF too big) | HW05 | `solve::judge`, `prove::check_checker_size` | `outcomes::a_conflict_budget_of_zero_or_one_...`, `solve::tests`, `prove::tests` |
| control missing or survived | HW06 | `control` | `controls`, `flaky` |
| vacuous constraints | HW07 | `prove::check_nonvacuity` | `step` (contradictory `Env`) |
| enumeration, native form or control disagree with SAT | HW08 | `enumerate`, `prove::calibrate` | `enumeration`, `flaky` |
| stale or malformed receipt | HW09 | `receipt::check` | `receipts` |
| claim misuse (`Env` reads state, width, fault) | HW10 | `miter`, `eval` | `step`, `hostile`, `flaky` |
| input refused, over a limit | HW01 | `limits`, `eval`, `import` | `hostile` |
| SAT that does not replay, lying model | internal error | `prove`, `solve::judge` | `outcomes`, `flaky`, `solve::tests` |

Labels never use forbidden words (`labels::FORBIDDEN_WORDS`, tested), and the `Rung` enum has no
variant above `Checked`/`Exhaustive`.

## Loop and allocation audit

| Where | Bound | Source of the bound |
|---|---|---|
| `Concrete`/`Symbolic` ops | width at most 2^16; AND nodes at most `max_ands` | `MAX_WIDTH`, `Limits::max_ands` |
| `Miter::build` | one pass over the claim; cones walked iteratively, once per node | `max_ands` |
| `solve_cnf` | `max_conflicts` conflicts | `Limits` (50,000 at most) |
| `drat-check` | `Limits::default()`: 2^20 variables, 2^32 work | not raisable |
| `enumerate` | 2^enum_bits patterns, 64 per word | `enum_bits` at most 30 |
| `mutate::catalogue` | at most `max_candidates` candidates | `Limits` (256 at most) |
| `control` | one solve per candidate, then one per compared group | `max_candidates`, group count |
| `receipt::gen`/`check` | rows times a constant; ids and tokens validated | job list |
| `propagation_refutes` | one visit per clause per assignment | fixed point of unit propagation |
| `cone_cells`, `cone_reach` | iterative, one visit per node | netlist size |

## Worst-case table

Measured in release mode on the ripple adder of the tests (the route budget, `Limits::default()`):

| Design | AIG inputs | AND nodes | Variables | Clauses | Conflicts | Checker work | Wall time |
|---|---|---|---|---|---|---|---|
| 2-bit adder | 5 | 37 | 40 | 106 | 24 | 5,473 | under 1 ms |
| 4-bit adder | 9 | 79 | 86 | 232 | 103 | 60,184 | about 1 ms |
| 6-bit adder | 13 | 121 | 132 | 358 | 205 | 140,938 | about 2 ms |
| 8-bit adder | 17 | 163 | 178 | 484 | 232 | 157,382 | about 5 ms |

Ceilings: 50,000 conflicts; checker work 2^31 under a checker that stops at 2^32; an enumeration
of at most 2^30 patterns (2^24 words); a miter of at most 2^22 AND nodes, and a CNF of at most
2^20 variables (above that: `HW05`, no verdict).

## Pending (not in slice 1)

- `reset` (5.3), `invariant` and `bmc` k-induction (5.5), `refine` (5.6), and the case split (11.2).
- The `M-relax` and `M-spec` necessity controls and the cycle-simulator replay of 7.
- A partial `check` at a lower `enum-bits`.
- The `abs`, `k` and `diff-start` receipt fields.
- The `ingot4-proofs` program and every chip claim: this crate names no chip.

## Running

```bash
cargo test --locked -p hw-proof
cargo clippy --locked -p hw-proof --all-targets -- -D warnings
```
