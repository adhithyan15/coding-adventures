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

## How a claim is checked

1. The netlist is imported to a cut AIG (`hnl-aig`); the shape of the claim is checked.
2. A **miter** is built from the transition's own output and next-state edges. `Env` and `Inv`
   are unit-asserted constraints (no solver assumptions). An `Env` that reads state, or an
   `Inv` that reads an input, is `HW10`. So is a claim whose code leaves the graph in a shape
   the engine did not hand it: an extra free variable, a changed netlist part, a node that
   reads a node at or above itself, or a returned edge that is not a node of the graph.
3. **Non-vacuity** (6.4): the constraints alone must be satisfiable and their model must replay.
4. One CNF, `cdcl-sat` under a conflict budget with a DRAT proof, `drat-check` under
   `drat_check::Limits::default()`, which is never raised. UNSAT with an accepted DRAT is the
   only pass. A SAT model is decoded and replayed on the concrete side; a model that does not
   replay is an internal error, never a verdict.
5. When the design has at most `enum_bits` AIG input bits, **every** input pattern is
   enumerated 64 at a time and enumeration must agree with SAT (calibration). A
   `domain: full` row is emitted **only if the claim has a native-integer form**
   (`with_native`, VER18 7.5), because that row's label says the specification was checked
   against a native function; without one, only the `/miter` row is emitted. A restricted row
   (a claim with `Env` or `Inv`) is `tested`, and its `cases` field is the **live** count: the
   patterns on which the constraints hold, not `2^n`.

   **Two forms are only compared by enumeration.** A claim with separately written symbolic
   and concrete forms (`from_parts`, `with_env_parts`) or a native form is **refused** (`HW10`)
   when the block has more AIG input bits than `enum_bits`: above that, nothing would compare
   the forms, and a symbolic form that differs from the concrete one could earn a `checked` row
   (`round3::a_two_form_claim_on_a_block_too_big_to_enumerate_is_refused_not_checked`, a 16-bit
   adder with a one-point trojan). A claim written once (`comb`, `step`, `with_env`) is not
   affected.

   **Enumeration has a work budget.** `enum_bits` (at most 30) bounds the patterns, not the
   time, so one enumeration is also capped at `limits::MAX_ENUM_WORK` = 2^30 units: 64-lane
   words times (AND nodes + port bits + 1), plus 64 lanes of (port bits + input bits + 8) per word
   when a native form is cross-checked, about a second in release. A block within
   `enum_bits` but over the budget is treated as above `enum_bits` (SAT path only; a two-form or
   native claim is `HW10`), and `enumerate` called directly refuses it (`HW01`). A 12-bit ripple
   adder (25 bits, about 10^8 units) is enumerated, a 14-bit one (29 bits, about 1.7 * 10^9)
   is not (`tests/enum_work.rs`). Measured on the ripple adder with a native form (whole
   `prove`): 17 input bits 17 ms, 21 bits 0.26 s, 23 bits 1.1 s in release (13.8 s debug).
6. **Sabotage controls** (7): a one-edit mutation of the netlist (or a flipped specification
   group) must come back SAT *and* replay, for the claim and for each compared group. A control
   that comes back UNSAT fails the run (`HW06`). `Env` and `Inv` are rebuilt for every control;
   each control's predicates are compared with those of the miter that was solved (one
   reference, a structural digest that no node index enters), and a difference is `HW10`.
7. Receipts (8.2) are produced by `gen` and compared by `check` byte for byte (`HW09`).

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
// Without a native form: one row, gate/chip/mux/miter (rung checked).
// let claim = Claim::comb("gate/chip/mux", "mux spec v1", &Mux);
// With one: also gate/chip/mux/exhaustive (domain: full), because the native form is
// what the `full` label says was checked against.
// let claim = claim.with_native(|io| NativeOut {
//     outputs: vec![if io.inputs[2] == 1 { io.inputs[1] } else { io.inputs[0] }],
//     next: 0,
// });
// let report = prove(&claim, &net, &Limits::default())?;
```

`Claim::step` takes a `Spec` whose `SpecOut::next` is the successor state; `with_env`,
`with_inv` and `with_native` add the environment, the invariant and a native-integer
cross-check. `gen` **refuses every claim that carries an `inv` or a `reset`** (HW10), before
running it: such a row cites an `invariant` row and a `reset` row, and slice 1 has neither claim
kind, so no citation can be established, whatever id it names (a missing row, the claim itself,
an unrelated row). `Row::render` refuses such a row too, and `rung_of` ranks it no higher than
`tested`. `prove` still accepts `with_inv` (the engine's own tests use it).
`gen(chip, &limits, &jobs)` renders a receipt and `check(chip, &limits, &jobs,
&text)` regenerates it and compares byte for byte.

## Outcomes

| Outcome | Code | Where it comes from | Test |
|---|---|---|---|
| holds (UNSAT, DRAT accepted) | none | `solve::judge` | `comb::a_four_bit_adder_holds_...` |
| counterexample (SAT, replayed) | HW03 | `prove::replayed_counterexample` | `comb` (mutated adder, transposed mux) |
| DRAT rejected or absent, or over the checker's own limits (including a CNF above its variable limit) | HW04 | `solve::judge_checked`, `prove::check_checker_size` | `outcomes::a_tampered_drat_is_rejected_with_hw04`, `solve::tests` |
| no verdict (conflict budget, or accepted proof over the `check_work` budget) | HW05 | `solve::judge`, `solve::judge_checked` | `outcomes::a_conflict_budget_of_zero_or_one_...`, `solve::tests` |
| control missing or survived | HW06 | `control` | `controls`, `flaky` |
| vacuous constraints | HW07 | `prove::check_nonvacuity` | `step` (contradictory `Env`) |
| enumeration, native form or control disagree with SAT | HW08 | `enumerate`, `prove::calibrate` | `enumeration`, `flaky` |
| stale or malformed receipt | HW09 | `receipt::check` | `receipts` |
| claim misuse (a claim that replaces the symbolic domain it was given, a two-form claim above `enum_bits`, an empty job list, a chip name with a forbidden word, `Env` reads state, width, fault, a foreign AIG edge as a result or as an operand, extra free variables, a replaced graph, a predicate that changes between builds, a claim that cites an `inv` or a `reset` given to `gen`, an id that is not `[A-Za-z0-9_./-]` or carries a forbidden word as a token) | HW10 | `miter`, `eval`, `receipt`, `control` | `step`, `hostile`, `flaky`, `review`, `miter::tests` |
| input refused, over a limit | HW01 | `limits`, `eval`, `import` | `hostile` |
| SAT that does not replay, lying model, or a disagreement the independent cycle model does not reproduce | internal error | `prove`, `solve::judge`, `eval::machine_confirms` | `outcomes`, `flaky`, `solve::tests`, `eval::tests` |

Every SAT counterexample, for the claim and for each control, is replayed twice: on the AIG
evaluator and on `hnl_flat::Machine`, the reference cycle model, which shares no code with
`hnl-aig`. The disagreement must reproduce on both; each of the three call sites (the claim's
counterexample, a control's model on the sabotaged side, the same model on the unmutated
netlist) has a test that hands it the wrong netlist. (Enumeration itself reads the AIG evaluator;
`review::the_cycle_model_agrees_with_the_aig_evaluator_on_every_pattern` cross-checks it against
the model on every pattern of two designs.)

The `spec` field of a row is the digest of the **caller-supplied specification text**, not of
the specification code: it binds the words the caller wrote, so changing the code without
changing the text does not change the receipt. Keep the two in step.

Labels and messages never use forbidden words (`labels::FORBIDDEN_WORDS`), and the `Rung` enum
has no variant above `Checked`/`Exhaustive`. Two tests hold the line: `tests/words.rs` scans
every string literal of `src/` (decoded as the compiler decodes it, alone and joined with its
neighbours, test modules excluded by brace matching), and the wrappers in `tests/common` check
the `Display` of every failure any suite provokes.

Identifiers (claim, constraint and module ids) are matched **on whole tokens**: an id is split on
`_ . / -`, and a forbidden word is carried when its own words are consecutive tokens. So
`gate/x/proved` and `a/proof_of.correctness` are refused (HW10) while `improved-adder` is an
ordinary name. The price: a word glued to other letters with no separator is a different token.

## Loop and allocation audit

| Where | Bound | Source of the bound |
|---|---|---|
| `Concrete`/`Symbolic` ops | width at most 2^16; AND nodes at most `max_ands` | `MAX_WIDTH`, `Limits::max_ands` |
| `Miter::build` | one pass over the claim; one pass over the nodes for the structural checks; cones walked iteratively, once per node | `max_ands` |
| `cone_digest` | iterative; one hash per cone node, memoised in a table of the cone's size | `max_ands` |
| `solve_cnf` | `max_conflicts` conflicts | `Limits` (50,000 at most) |
| `drat-check` | `Limits::default()`: 2^20 variables, 2^32 work | not raisable |
| `enumerate` | 2^enum_bits patterns, 64 per word; words * (ANDs + port bits + 1, + 64 * (port bits + input bits + 8) with a native form) at most 2^30 | `enum_bits` at most 30, `MAX_ENUM_WORK` |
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
2^20 variables (above that: `HW04`, a limit of the checker).

## Pending (not in slice 1)

- `reset` (5.3), `invariant` and `bmc` k-induction (5.5), `refine` (5.6), and the case split (11.2).
- The `M-relax` and `M-spec` necessity controls, and the cycle-simulator (`hardware-vm`) replay of 7
  (the independent replay here is `hnl_flat::Machine`, the reference model).
- Enumeration through the independent cycle model (only the counterexample and control replays use it).
- A per-run wall-clock budget for enumeration.
- Establishing an `Inv` or `reset` (`gen` refuses any claim that cites either until it can).
- A partial `check` at a lower `enum-bits`.
- The `abs`, `k` and `diff-start` receipt fields.
- The `ingot4-proofs` program and every chip claim: this crate names no chip.

## Running

```bash
cargo test --locked -p hw-proof
cargo clippy --locked -p hw-proof --all-targets -- -D warnings
```
