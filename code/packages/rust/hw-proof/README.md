# hw-proof

The chip-generic hardware-proof engine of VER18 (`code/specs/VER18-hardware-proofs.md`; issues
#20800 and #20801). It turns "this netlist implements that specification" into a SAT question
and keeps the discipline that makes the answer evidence. It is a **library only and contains no
chip names**: a chip is a sibling program that supplies netlists, specifications and claim ids.

**Slice 1** (0.1.0) implements `comb-equiv` (VER18 5.1) and `step-equiv` (5.2), with the
enumeration, sabotage controls, non-vacuity check and receipts around them.

**Slice 2** (0.2.0; issues #20803 and #20804) added the transition-system claims
and the citation closure that makes a step claim stated under an invariant mean something:

| Claim | Constructor | Rows | Rung |
|---|---|---|---|
| `reset`, first form (5.3): from any state, one reset clock reaches `init` | `Claim::reset(id, src, &rst, &init)` | one, id = claim id | `checked` |
| `invariant` (5.5): a conjunct set, 1-induction | `Claim::invariant(id, src, &rst)` then `with_conjunct(name, &p)` or one `with_predicate(&p)` | `base_j` and `step_j` per conjunct | `checked` |
| `bmc(N)` (5.5): the conjunction holds on the first `N` states after the reset image | `Claim::bmc(id, src, &rst, n)` | one, id = claim id, `bounded N` | `bounded(N)`, below `checked` |
| citation closure (8.8) | `with_inv(inv_id, reset_id, &p)` and `with_rst(&p)` on a comb or step claim | adds `cites` to the citing rows | the weakest cited row at most |

**Slice 3** (this version, 0.3.0) adds the variable-cycle refinement claim and the second form of
`reset` that it cites:

| Claim | Constructor | Rows | Rung |
|---|---|---|---|
| `reset`, second form (5.3): from any state with `Rst`, one clock reaches `Boundary and Inv and Init_A(abs)` | `Claim::reset_second_form_of(id, &r)` | one, id = claim id, kind `reset-second-form` | `checked` |
| `refine` (5.6): K clocks of the netlist implement one instruction of a specification machine | `Claim::refine(id, &r, inv_id, reset_id)` | one, id = claim id, `k <K>`, kind `refine`, cites the invariant and the second-form reset | `checked`; `LABEL_REFINE_OBS` only with a memory port observed |

A non-empty don't-care set on the **first** form of `reset` is still refused (`HW10`): its
justification is the `refine` claim, which does not cite the first form here.

### A refinement in a page

```rust,ignore
// The specification machine: fields, step_A, Init_A, ext, done_k, obs_k (generic over BvDomain).
// Each function returns `Result<_, String>`: an `Err` (an ISA model that failed) is an internal error.
impl Machine for ToyIsa { /* fields, step, init, ext, done, obs */ }

let isa = ToyIsa::new();
let r = Refinement::new(&isa, include_str!("toy.rs"), 2)         // K = 2
    .abs(AbsMap::new()
        .field_range("pc", 6, 3).field_range("acc", 0, 3)       // wiring only
        .control(&[3, 4, 5, 9, 10]))                            // every other flop
    .boundary("phase0", &phase_is_0)                            // Boundary: listed one by one
    .inv(&z_is_0).inv(&lat_clear_in_phase_0)                    // Inv: proved by the invariant claim
    .rst(&rst_input)                                            // reads reset inputs only
    .observe_memory("addr")                                     // (d) is mandatory for it
    .observe("acc")
    .ignore_output("ph")                                        // every port is classified
    .data_input("rom")                                          // the cut memory's data pins
    .reset_input("rst");                                        // the pin(s) Rst reads, one bit each; a TEST pin would be control_input

let jobs = vec![
    Job { claim: Claim::invariant("gate/c/inv", src, &rst).with_conjunct("z_low", &z_is_0)
                 .with_conjunct("lat_clear", &lat_clear_in_phase_0).into(), net: &net },
    Job { claim: Claim::reset_second_form_of("gate/c/reset2", &r), net: &net },
    Job { claim: Claim::refine("gate/c/refine", &r, "gate/c/inv", "gate/c/reset2"), net: &net },
];
let receipt = gen("c", &Limits::default(), &jobs)?;

// A client that needs the ROM address to have been observed asks for it by name:
let refine_row = receipt.rows.iter().find(|r| r.id == "gate/c/refine").unwrap();
// ... which input is the memory's data, and which pins are reset (a row under an `Env` is never a basis):
assert!(refine_row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));  // read from the row's iface, not its label
```

The refine row is emitted only if the invariant and the second-form reset are in the same job list,
pass in the same run and carry equal `iface` parts. `tests/common/toy.rs` is a complete worked
example: a 2-clock accumulator CPU with an external ROM, a phase flop and an address output.

What is checked structurally (each `HW10`, before any solver call): completeness and coverage of
`abs`; no D bit in the cone of `abs`; causality of `done_k` and `ext` (clocks up to k) and of
`obs_k` (clocks before k); `Init_A` reads no input; the cone of a memory output port holds no data
input of the same clock; `Env` and `Rst` read only inputs, and, when a memory port is observed, `Rst`
reads only declared reset inputs and `Env` no bit of a declared data input (in the refine claim and
in its second-form reset claim); `Boundary` and `Inv` read only state; every
output port classified (`observe_memory`, `observe`, `ignore_output`); and, when a memory port is
observed, every input port classified exactly once (`data_input`, `reset_input` or `control_input`;
the clock pin is exempt).

`Row::supports_isa_equivalence(required_memory, required_data, required_reset)` is the consumer-side
contract (VER18 5.6). It is true only for a `refine` row labelled `LABEL_REFINE_OBS` that is consistent,
did not fold to a constant, observed every name in `required_memory` as a memory port, lists every
name in `required_data` in its `data=`, has a `reset=` list **exactly equal** to `required_reset`, and
carries **no `Env`** (an `Env` can pin the very data input the memory-port rule exists to expose).
**All three lists must be non-empty**: an empty one answers `false`, because only the consumer knows
which pins are the cut memory's address and data and which are reset, and a row taken at its own word
could have declared a spare pin. It is per-row: it
does not resolve citations, so it is meaningful only on rows produced by `gen` or accepted by `check`.
The engine checks the netlist side only against the data inputs a claim declares, which is why every
input must be classified. A claim that observes no memory port may declare `control_input`s (they are
validated) but need not.

**What a passing row means.** For every value of every input other than the named reset pins, at
every clock (every ROM content, every level of every control pin), with the reset pins where `Rst` is
false, the netlist refines the machine of the row's `spec`. No claimant-supplied predicate narrows
those inputs:

| predicate | may read | why it cannot narrow a data input |
|---|---|---|
| `Env` | non-data inputs | a data bit in its cone is `HW10` at gen time; and any `Env` at all makes the predicate false |
| `Rst` | declared reset inputs only | the refinement assumes `NOT Rst`, so `Rst` is an `Env` in disguise (`rst \| rom[3]`, `rst \| test`): any non-reset bit in its cone is `HW10`, in the refine claim and the second form; the reset inputs are in the row (`reset=`) and must equal the consumer's list |
| `Boundary`, `Inv` | state bits | assumed at the start of an instruction, re-proved at its end (b) and after reset (second form) |
| `done`, `ext`, `obs`, `step`, `Init_A` | the ROM byte, causally | compared, never assumed; an input with no `done_k` violates (a). They are the specification (`spec` digest) |
| class predicates | the ROM byte | non-vacuity witnesses only |

The row carries the digest of `Rst` and the names of the inputs it may read; that its cone stays
within them is enforced by the engine in `gen` and again in `check`, which rebuilds the claim. What
is left to the consumer is the function: `Rst` may be any satisfiable, falsifiable function of the
named reset pins (for one one-bit pin: its polarity).

Honest limits of slice 3:

- The case split by instruction class (VER18 11.2) is **pending**. Classes given by `Machine::cases`
  are witnessed non-vacuous (`HW07` if one is empty) but the miter is not split; the toy design fits
  the default budget (`max_refine_ands` 2^21).
- A claim with no `observe_memory` port builds and its row carries `LABEL_REFINE_NO_OBS`; it is not a
  basis for `gate.isa-equivalence` (`Row::supports_isa_equivalence`, which also reads the
  memory port names from the row's `iface`, so a claim that declared `acc` its memory port and
  ignored the address is not a basis for `addr`; and is false for a row whose obligation folded to a
  constant).
- The second form is bound to the refine claim by `init` (the digest of `Init_A`) and `mach` (the
  digest of the model source, the field layout and `step_A` at clock 1), as well as `boundary`,
  `bonly`, `inv`, `abs`, `rst` and `env`.
- A `SAT` counterexample is not classified as *realisable* by a real ROM (VER18 5.6): not done.
- `abs` is wiring: no inversion, no arithmetic.
- `conj-controls` on a refine row is, like slice 2, a self-check of the builder and the replay.
- The model is Rust, not a formal specification language (the label says so).

## Where it sits in the stack

```text
  hnl-flat FlatNetlist --hnl-aig--> CutAig          spec written once against BvDomain
                                      |                       |
                                      +-----------+-----------+
                                                  v
   bit-blaster (Aig, Tseitin) -> cdcl-sat (conflict budget, DRAT) -> drat-check (default limits)
   hw-proof: domain, claim, eval, miter, solve, enumerate, mutate, control, induct, prove, receipt
```

It depends on `hnl-flat`, `hnl-aig`, `bit-blaster`, `cdcl-sat`, `drat-check`, `lrat-check` and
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
   `drat_check::Limits::default()`, which is never raised. The solver also hands over an
   LRAT certificate for the same refutation, and `lrat-check` (a separately written checker,
   VER11 section 8) must accept it too: UNSAT with **both** certificates accepted is the
   only pass, and a disagreement either way round is HW04. `max_check_work` is applied to
   each checker's own work count: over it on either side is the same HW05 no verdict. The LRAT
   check changes no receipt byte: the certificate id, `check_work` and every committed field
   come from the DRAT side. Both checkers are handed the same formula text from
   `cdcl_sat::write_dimacs` (an untrusted serializer): the readers are independent, the text is
   common to both, and that is a remaining limit (VER11 section 8.3). A SAT model is decoded and replayed on the concrete side; a model that does not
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

```rust,ignore
// The mod-3 counter of VER18 3.8: reset reaches 0, and `!(q1 & q0)` is 1-inductive.
let reset = Claim::reset("gate/c/reset", "reset spec", &RstInput, &[false, false]);
// `Claim::invariant` and `Claim::bmc` return a `PredicateClaim`: the only type with
// `with_predicate` / `with_conjunct`. `.into()` makes it a `Claim` (for a `Job`).
let inv = Claim::invariant("gate/c/inv", "inv spec", &RstInput).with_predicate(&NotThree);
let step = Claim::step("gate/c/counter", "counter spec", &CounterSpec)
    .with_inv("gate/c/inv", "gate/c/reset", &NotThree)
    .with_rst(&RstInput);
// gen(chip, &limits, &[job(reset), job(inv), job(step)]) emits all five rows, the step rows
// citing `gate/c/inv/base`, `gate/c/inv/step` and `gate/c/reset`.
```

`Claim::step` takes a `Spec` whose `SpecOut::next` is the successor state; `with_env`,
`with_inv` and `with_native` add the environment, the invariant and a native-integer
cross-check. `prove` on a claim stated under an invariant still runs; **`gen` emits it only
if the citation closes** (VER18 8.8): the cited invariant claim and its reset claim must be
in the same job list and pass in the same run, the citing claim must state its `Rst`
(`with_rst`), and the `inv` (digest of the conjunct set) and `rst` parts of its `iface` must be
structurally equal to the cited rows'. A missing, failed or mismatched citation is `HW10` and no
row of the citing claim is written; a row that cites carries `cites`, and `rungs(&rows)` ranks it
no higher than its weakest cited row (`rung_of` alone ranks it `tested`: it cannot see the
closure). `Row::render` refuses a row that cites without `cites`. No cycle can exist: the cited
claims are `invariant` and `reset` claims, which cite nothing.

**The closure holds by construction.** "Passed" is not "emitted": a claim can pass its own gates
and still emit nothing, and whatever cites it must then emit nothing either. So:

```text
  check_job_list   before anything runs: unique claim ids, and no two claims that could emit
                   the same row id (planned from the claims' shapes). A list that breaks this is
                   refused whole (HW10): gen AND closure return Err, no row of any claim.
  resolve          ONE function behind gen, check and closure. A least fixed point over job
                   POSITIONS: a job enters the emitted set only after the jobs it cites are in
                   it. A cited job that emits nothing, for ANY reason, takes its citers with
                   it, transitively; a citation cycle never enters.
  audit            the emitted rows, read alone, row by row: no id twice; consistent fields;
                   at most 256 sorted cites; every cited id an emitted reset or invariant row
                   that cites nothing; ONE reset row (the row's `reset`); a base AND a step
                   row per cited conjunct of the row's `inv`; equal module, inv, rst and env.
                   A violation is an internal error: nothing is printed.
  rungs            runs the same per-row audit on whatever rows it is handed, and ranks a
                   row that fails it `tested`.
```

**No assumption without a citation.** The miter of a step claim assumes the `Inv` it is stated
under. The only way to state one is `with_inv`, which records the citation; the conjunct
builders that add a predicate without one exist on `PredicateClaim` only, and the engine
refuses (`HW10`) a block claim with a predicate and no cited invariant however it was built. In
the receipt, an `inv=` digest appears in a row's `iface` exactly when the row is an invariant
or bmc row or it cites, and a `restricted:` domain names the `env` and `inv` ids that
restricted it (never an empty list).

**The reset row has its own `Rst`.** The `rst` digest of a citing row is compared with the
invariant rows' and with the reset row's. A reset claim proved under a narrower `Rst` (true on
fewer reset clocks) is a true claim and not a citable one
(`citation::a_reset_claim_under_another_rst_than_its_citers_is_not_a_citable_reset`).

**Claim code is called once per build.** `Env`, `Rst` and each conjunct of an `invariant` or
`bmc` claim are called exactly once per build, over the clock-0 inputs and the state variables.
`P(d(s,i))` in a step obligation and `Env` at each later clock of a `bmc(N)` are **structural
copies** of that one cone with its variables substituted, not further calls. The checks and the
`iface` digest are of that single instance, so a predicate with internal state cannot be one
function where it is assumed and another where it is proved. Between builds (the proof, every
control, every witness) the digests of `Env`, `Rst`, each conjunct and the specification's
compared bits must be equal (`HW10`); `tests/single_call.rs` has predicates periodic in their
call count, and the fuzz runs a two-faced predicate set every round.

A `bmc` claim named `gate/c/inv/base` beside an invariant claim `gate/c/inv` is the list error
the first line is about (`tests/closure.rs` has that list in every order, and a property test
over random job lists).

**The `Env` rule is exact equality.** The citing claim's `env` digest must equal the cited rows'
(or be absent where theirs is). A claim under a *stronger* `Env` than its invariant's is refused
even though citing would be sound; the case split will need "the cited `Env` is a conjunct of
the citing `Env`" (VER18 14.4).
`gen(chip, &limits, &jobs)` renders a receipt and `check(chip, &limits, &jobs,
&text)` regenerates it and compares byte for byte.

### New receipt fields (additive)

A row of a new kind, or one that cites, ends with ` kind <k> bounded <n|-> cites <ids|->`;
the chip client's slice-1 rows have none of it and stay byte-identical. `kind` is one of
`reset`, `invariant-base`, `invariant-step`, `bmc`, `step-equiv` (a comb-equiv claim cannot be stated under an invariant, so it has no slice 2 kind),
and, from slice 3, `reset-second-form` and `refine`. The `iface` of the last two is
`K=<n>,boundary=<h>,bonly=<name>:<h>[+..],inv=<h>,abs=<h>,rst=<h>[,env=<h>],init=<h>,mach=<h>`, and for
`refine` also `,ext=<h>,done=<h>[,obs=<h>],memory=<names>,optional=<names>,ignored=<names>,data=<names>,reset=<names>,mem=<m>`. `iface` is
`K=<n>[,env=..][,inv=..][,rst=..]` where `inv` is the digest of the **sorted conjunct cone
digests** and `rst` the cone digest of `Rst`. Example, a `bmc(3)` row (digests shortened):

```text
claim gate/c/bmc netlist hnlf-sha256:a2aa.. module mod3 module-sha hnlf-sha256:a2aa.. method sat-drat k 3 domain - cases - and 21 vars 25 clauses 62 cnf 780b.. spec 4596.. abs - iface K=3,inv=2cba..,rst=27c2.. inv - reset - env - verdict unsat collapsed propagation-only control sat control-index 0 conj-controls 3/3 witness witnessed diff-start - label bounded_model_check_to_3_clocks_after_reset,_DRAT_certificate_checked_by_drat-check kind bmc bounded 3 cites -
```

Reading `control`: `sat` is a netlist mutation the obligation's SAT query killed; `sat-reset-network`
is the whole reset network flipped at once (every `DFF_R` to `DFF_S` and back), offered only when at
least two reset or set flops lie in the cone of influence of the obligation and used when no single
mutation killed it; `control-index` is the position of the killing control in the candidate list the
obligation was offered (netlist mutations first, the reset network last). Every citing row also names
the `env` digest it was proved under: the closure refuses a citation whose `env` differs from the cited
rows' (both absent counts as equal).

The `bmc(3)` row above carries `bounded 3`, `k 3` and the label `labels::label_bmc(3)`.

Reading `conj-controls k/n`: always `n/n` on an emitted row, and **not independent evidence**.
A per-conjunct control negates what one conjunct compares and must be SAT with a model that
replays; once the obligation is UNSAT and its premise is witnessed, that is true by logic
alone. It checks that the builder really reads each conjunct and that the replay agrees. The
control that could have come out the other way is the netlist mutation (`control`,
`control-index`); the `M-relax` necessity control is not done (see Pending).

## Bricks: the claim a second chip can cite (ING05 K1b)

A brick (an adder, a register file) is proved once, under the chip token `brick`, and a chip cites
the claim. This crate carries the receipt side. `src/brick.rs` has the full account; in short:

```text
  claim gate/brick/<name>/<slug>/miter ... kind block bounded - cites - brick <name> v<N> params <p> contract -
  brick-claim <name> v<N> params <p> module-sha <hnlf> kind <comb|seq> requires <ids> claim-sha sha256:<hex>
  brick-cite  <name> v<N> params <p> module <M> module-sha <hnlf> claim-sha sha256:<hex> relies <ids>
```

```rust,ignore
let tag = BrickTag::new("ripple-adder", 1, "width=4", None)?;
let claim = Claim::comb("gate/brick/ripple-adder/width4", "", &spec)
    .with_model_files(&[("adder_spec.rs", src_bytes)])?   // spec digest over a list of files
    .with_brick(tag);
let text = hw_proof::gen("brick", &limits, &[Job { claim, net: &net }])?.text;
let rows = brick::parse_receipt(&text)?.rows;
let line = brick::derive_claim(&rows, "ripple-adder", 1, "width=4", BrickKind::Comb)?;
let receipt = brick::with_lines(&text, &[line.render()?])?;
brick::verify_claims(&brick::parse_receipt(&receipt)?)?;       // what `check` recomputes
```

`claim-sha` is over `brick-claim-sha 1`, the kind and the listed rows. `gen_brick` / `check_brick`
generate and check a brick receipt with its claim lines in one call, and `CiteLine::parse_with_verb`
reads the citation shape under another verb (the K1a lock line). Completeness comes from the receipt's
own rows: K1a takes the kind and the invariants from the registration.

`check` refuses, as `BrickError`, a claim that lacks a required obligation, a `claim-sha` mismatch,
a citation that relies on less than its kind needs (comb: the miter; seq: a reset, a functional step
row, every invariant base and step), a base without its step by exact id, and any malformed line.
It does **not** check that the chip netlist contains a module with the cited `module-sha`: that is the
chip's own `check` (K1a and K3). The label (pinned or re-run) is the chip client's statement; the
report prints it as `(claimed)`. `ca-assurance-report` reads the same lines with its own parser and labels each
citation **pinned** or **re-run** (VER18 8.8.1).

## The sweep: does every single-cell edit of a design get caught? (ING05 K4)

`hw_proof::sweep` takes a netlist and the claims about it and runs **every** edit of the mutation
catalogue (`Sibling`, `MuxSwap`, `FlopSibling`, `ResetNetwork`, `Invert`, `Stuck`) through them. Each
mutant ends in one of three bins. **Every** claim the engine can run is run on every mutant: the
`comb-equiv` and `step-equiv` miters and the `reset`, `invariant` and `bmc` claims (a step claim whose
`Env` excludes reset cannot see a reset fault; the reset claim can).

```text
  killed       a claim fails on the mutant: a SAT counterexample, replayed
  equivalent   every claim holds, and a miter mutant-vs-original under the step claims' own Env and Inv
               is UNSAT with a DRAT certificate that drat-check accepted (LABEL_EQUIVALENT)
  survivor     anything else (the mutant differs, or no verdict inside the budget): the gate fails
```

An *equivalent mutant* is an edit that does not change what the design does (the `AND` of
`a | (a & b)` stuck at 0). What the miter establishes is **one-step equality on the constrained
points**: the same outputs and next state on every input satisfying `Env` and every state satisfying
`Inv`. The report says which case it was, and they are not the same kind of fact:

* `Scope::Everywhere`: no constraint was used; a redundant gate. The only equivalent that leaves the
  score's denominator.
* `Scope::UnderEnvInv`: equal only where the claims look. The claims are narrower than the design at
  this cell. It **stays in the denominator** (so the score is below 100%), and `passes()` fails on it.

The mutation score is `killed / (total - equivalent everywhere)`, by catalogue name and overall; every
report prints `killed of total` beside it.

**What "no survivor" says.** If every miter claim holds on the mutant, the mutant equals the original
under the same constraints (equality is transitive), so with the engine's own check a survivor can only
be a budget `Unknown`, a checker limit, an import failure, the aggregate budget spent, or an `HW08`
disagreement; with `sweep_with`, a weaker caller's check. So `survivor_free()` alone says only that the
claims hold and the solver finished. The information is the kill count and the constrained-equivalent
count; `passes()` is `survivor_free()` and no constrained equivalent.

```rust,ignore
use hw_proof::sweep::{sweep, SweepConfig};
let report = sweep(&net, &[&claim], &SweepConfig::default())?;   // Err: the sweep could not be run
assert!(report.passes());                                         // no survivor, no Env/Inv-only equivalent
for line in report.lines() { println!("{line}"); }                // score by catalogue name
```

`sweep_with` takes your own check in place of the engine's (the old per-block sabotage tests were
that); `equivalent_under` and `equivalence_certificate` answer the single question for one pair of
netlists, and the certificate text can be re-run through `drat-check` by anyone. Where a claim is small
enough to enumerate (`SweepConfig::enum_work_cap`, a deterministic work count of 2^20 by default), the
enumeration is cross-checked against the SAT verdict on every mutant (`Work::enumerated` of
`Work::miter_pairs`, printed in `lines()`). That per-mutant walk (`enumerate::enumerate_netlist`) compares
the netlist with the concrete specification only: the native cross-check never reads the netlist and is
done once, by `prove`, for the design the receipt is about. The real instance of a big brick is swept by SAT alone.
`SweepConfig::max_total_conflicts` (2^24) is an aggregate budget over every solve of the sweep: when it is
spent the remaining mutants are `undecided` survivors. `refine` and the second form of `reset` cannot be
run on a mutant: they are named, and then no mutant is called equivalent. No wall-clock figure is read
anywhere.

## Structural boundary checks (A5, #22228)

The proofs rest on a cut model: one clock, and asynchronous controls that depend only on the reset input
(`gate.single-clock-domain`, `gate.reset.async-controls-state-independent`, VER18 section 9.3). Those are
facts about the netlist value, so `boundary` checks them instead of declaring them:

```rust
use hw_proof::{check_boundary, BoundaryRefusal};
# fn demo(net: &hnl_flat::FlatNetlist) -> Result<(), BoundaryRefusal> {
let (clock, reset) = check_boundary(net, "clk", "rst")?;
assert!(!clock.single_clock_vacuous()); // no flop: vacuous; reset.async_vacuous(): no R/S pin
# let _ = reset; Ok(()) }
```

A chip names its clock and reset ports; the check has no chip names. Refused: a gated clock, a second clock
input, a flop clocked from another flop, the clock read as data, an asynchronous reset or set driven from a
flop or from any input other than the reset, or through anything but a chain of single-input `BUF`/`NOT` cells
(`AND(rst, NOT rst)` is refused), and one port named as both clock and reset. A pass is a statement about the netlist, not about silicon: the
clock tree, the board's reset timing and the reset synchroniser stay declared. A chip program runs the check
on every netlist its receipts cite (`ingot4-proofs check-boundary`). The rung word is *structural-checked*: a total, deterministic decision by our own (uncertified) structural checker; no certificate and no independent checker; trust rests on `hw_proof::boundary` and its sabotage tests (assumption `tcb.hw-proof.boundary-check-correct`).

## Outcomes

| Outcome | Code | Where it comes from | Test |
|---|---|---|---|
| holds (UNSAT, DRAT accepted) | none | `solve::judge` | `comb::a_four_bit_adder_holds_...` |
| counterexample (SAT, replayed) | HW03 | `prove::replayed_counterexample` | `comb` (mutated adder, transposed mux) |
| DRAT rejected or absent, or over the checker's own limits (including a CNF above its variable limit) | HW04 | `solve::judge_checked`, `prove::check_checker_size` | `outcomes::a_tampered_drat_is_rejected_with_hw04`, `solve::tests` |
| LRAT rejected or absent, or the two checkers disagree (either way round) | HW04 | `solve::judge_checked` | `outcomes::a_tampered_lrat_is_rejected_with_hw04_even_when_the_drat_is_fine`, `solve::tests::the_two_checkers_must_agree` |
| no verdict (conflict budget, or accepted proof over the `check_work` budget) | HW05 | `solve::judge`, `solve::judge_checked` | `outcomes::a_conflict_budget_of_zero_or_one_...`, `solve::tests` |
| control missing or survived | HW06 | `control` | `controls`, `flaky` |
| vacuous constraints | HW07 | `prove::check_nonvacuity` | `step` (contradictory `Env`) |
| enumeration, native form or control disagree with SAT | HW08 | `enumerate`, `prove::calibrate` | `enumeration`, `flaky` |
| stale or malformed receipt | HW09 | `receipt::check` | `receipts` |
| a `refine` or second-form claim with a structural fault (completeness or coverage of `abs`, a D bit read, a non-causal `done`, `ext` or `obs`, a data input in the cone of a memory port, an unclassified output port, `Env`/`Rst` reading state, `Boundary`/`Inv` reading an input, K = 0, a name that forges the `iface`, a don't-care bit read by Boundary or Inv, a row whose label, kind, `K` or `mem` disagree), a citation of the wrong form or to another machine (`init` or `mach` differ) | HW10 | `refine_prove::plan`, `refine_prove::Rb::build`, `receipt` | `refine`, `refine_citation`, `refine_review` |
| a refinement obligation that is SAT ((a) to (d), or `Init_A` / a Boundary or Inv conjunct on the second form) | HW03 | `refine_prove::counterexample` | `refine`, `refine_fuzz` |
| claim misuse (a claim that replaces the symbolic domain it was given, a two-form claim above `enum_bits`, an empty job list, a chip name with a forbidden word, `Env` reads state, width, fault, a foreign AIG edge as a result or as an operand, extra free variables, a replaced graph, a predicate that changes between builds, a claim that cites an `inv` or a `reset` given to `gen`, an id that is not `[A-Za-z0-9_./-]` or carries a forbidden word as a token) | HW10 | `miter`, `eval`, `receipt`, `control` | `step`, `hostile`, `flaky`, `review`, `miter::tests` |
| input refused, over a limit (including `K` over `max_refine_k`, an unrolling past `max_refine_ands`, more than `max_obs_ports` observed ports, `max_refine_ports` output ports, `max_refine_solves` solves or `max_cases` classes, more than `max_conjuncts` conjuncts, `max_bmc_depth` clocks or `max_state_bits` bits, and an unrolling past `max_ands`) | HW01 | `limits`, `induct` | `hostile`, `transition_hostile`, `invariant`, `induct::tests` |
| a reset or base row whose reset value is wrong, an invariant that is not 1-inductive (the step row's counterexample may be unreachable: the row says which obligation, not that the property is false), a bmc violation | HW03 | `induct::counterexample` | `reset`, `invariant`, `fuzz` |
| a transition claim with no killing control, an empty conjunct, or a constant property | HW06 / HW07 | `induct::run_obligation`, `induct::nonvacuity` | `vacuity`, `invariant` |
| a citation that is missing, failed, not emitted, mismatched (module, `inv`, `rst` or `env` digest) or of the wrong kind, a comb-equiv claim stated under an invariant; a transition claim that cites; a forged row (fields that contradict each other) | HW10 | `receipt::resolve`, `receipt::Row::render`, `induct::check_claim` | `citation`, `closure`, `receipt_rows`, `transition_hostile` |
| a job list with a duplicate claim id, or two claims that could emit the same row id (the whole list is refused, in `gen` and in `closure`) | HW10 | `receipt::check_job_list` | `closure`, `review_slice2` |
| a transition obligation with no `Rst` where one is read, or a reset claim without one `init` value per state bit | HW10 | `induct::check_claim`, `induct::Ob::build` | `induct::tests` |
| SAT that does not replay, lying model, or a disagreement the independent cycle model does not reproduce | internal error | `prove`, `solve::judge`, `eval::machine_confirms` | `outcomes`, `flaky`, `solve::tests`, `eval::tests` |
| a specification machine function that returns `Err`, or whose concrete answers have another shape than its symbolic ones (a count or a width), in a model replay | internal error | `refine_prove::conc_eval`, `refine_prove::machine_failed` | `refine_review` |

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
| `lrat-check` | `Limits::default()`: 2^20 variables, 2^24 clauses, 2^32 work | not raisable |
| `enumerate` | 2^enum_bits patterns, 64 per word; words * (ANDs + port bits + 1, + 64 * (port bits + input bits + 8) with a native form) at most 2^30 | `enum_bits` at most 30, `MAX_ENUM_WORK` |
| `mutate::catalogue` | at most `max_candidates` candidates | `Limits` (256 at most) |
| `control` | one solve per candidate, then one per compared group | `max_candidates`, group count |
| `receipt::check_job_list` | one ordered-map insertion per claim id and per planned row id (two per conjunct of an invariant claim) | job list, conjuncts given |
| `receipt::resolve` | at most `jobs + 1` rounds of one pass over the jobs (each round decides at least one job or is the last); the structural check is citing rows times cited rows | job list |
| `receipt::audit`, `rungs` | one hash-map insertion per row; per citing row at most `MAX_CITES` lookups (a longer list fails before it is walked), no row cloned; `rungs` adds one `min` per cite | rows given, `MAX_CITES` per row |
| `induct::Template::over` | one new node per cone node of the single predicate instance, refused past `max_ands` before any is added; one binary search per operand | `max_ands` |
| `receipt::gen`/`check` | rows times a constant; ids and tokens validated | job list |
| `induct::Ob::build` | `max_bmc_depth` copies of the cut, each admitted only if `max_ands` still holds *before* it is added | `Limits::max_bmc_depth`, `max_ands` |
| `induct::run_obligation` | `2 x` conjuncts + 1 obligations, each one CNF and one solve; per-conjunct controls plus the netlist candidates | `max_conjuncts`, `max_candidates` |
| `induct::run_clocks` | one pass per clock, two engines | `max_bmc_depth` |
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

Slice 2 realistic sizes (release, `tests/invariant.rs::a_thirty_two_flop_chain_stays_inside_the_budget`,
run with `--ignored --nocapture`): 32 flops with 32 conjuncts (64 rows) in about 85 ms; `bmc(32)`
over the same design in about 30 ms; peak resident set about 6 MB. In debug builds the same run is
about 0.55 s and 0.4 s. The structured fuzz (300 designs of 1 to 5 flops, half of them shift chains and
half random logic of every reset style; random `Env`/`Rst` truth-table predicates; 1 to 3 conjuncts drawn
at random or from the oracle's reachability; random reset images; bmc depths on the oracle's
first-violation boundary; a citation scenario; each verdict cross-checked against explicit-state BFS on
`hnl_flat::Machine`, with tallies asserted as lower bounds so that every verdict is exercised) takes
about 3 s in release and about 26 s in debug.

## Systems other than a netlist (VER04y slice 6a)

The refine driver runs over a `TransitionSystem` (module `system`): a `Transition` (the AIG
edges `i`, `s`, `d`, `o`, the ports and an optional `I.init`), an identity, a control provider
(the sabotages the driver demands) and an optional replay engine. `NetlistSystem` is the
netlist path and gives byte-identical receipts; `prove_system(&claim, &system, &limits)` is the
public entry point for another system. A system with no reset pin has no `Rst`; it gets an
`init` row (`<id>/init`, row kind `init`) and a `refine` row that cites it, and a machine may
state its own invariant (`Machine::has_inv`, `Machine::inv`), which is obligation (e).
`tests/system_toy.rs` is a hand-built system that comes out `checked`, with sabotages found
as W0818-shaped counterexamples.

## The CNF encoding, checked without the solver (VER18 6.7; slice A3, #22226)

The DRAT checker shows a CNF is unsatisfiable. It cannot show the CNF is the *right* CNF, and every CNF in this
crate comes out of one function, `Tseitin::lit`. `tests/cnf_encoding.rs` tries **every assignment of every variable**
(the auxiliary gate variables included) of the CNF of each of the 19 cell kinds (1 to 4 pins), each of the four
flip-flop kinds (state variable, next-state variable, reset priority), each AND operand and root inversion, the
constant and input nodes, and, by unit propagation where the circuit is too wide to enumerate, the bit-vector
operations `and or xor add sub eq ult ite` at widths 1 to 4. The satisfying assignments, projected onto the ports,
are exactly the truth table, one per row (so the aux variables are defined, not merely allowed). The truth tables
are written in the test from VER18 3.3 and 3.5. The word is `exhaustive`; the judge is tested against a missing, a
wrong, an extra and an OR-for-AND clause. (Mutating three clauses of the real encoder, one at a time, and seeing the
suite fail was a manual check made when the test was written; no committed test does that.)

```rust
// the AIG an obligation's CNF is the Tseitin encoding of (and the edges it asserts, in order)
let obligations = hw_proof::obligation_aigs(&claim, &net, &Limits::default())?;
for ob in &obligations { /* ob.id, ob.aig, ob.roots */ }
```

`obligation_aigs` is the same builder as `prove` (a comb or step claim: `<claim>/miter`; reset, invariant, bmc: one
per row), so a test (`ingot4-proofs/tests/cnf_composition.rs`) and an outside tool (`ingot4-abc-votes`) can look at
the graph the CNF was made from. It narrows `tcb.bitblast.encoding-correct`; it does not discharge it.

## Pending

- k-induction with k > 1, and the case split (11.2) for `refine`.
- A non-empty don't-care set on the first form of `reset` (a `refine` claim does not cite the first form).
- The enumeration calibration of 7.4 for the new kinds (the fuzz against BFS stands in for it).
- The `M-relax` and `M-spec` necessity controls, and the cycle-simulator (`hardware-vm`) replay of 7
  (the independent replay here is `hnl_flat::Machine`, the reference model).
- Enumeration through the independent cycle model (only the counterexample and control replays use it).
- A per-run wall-clock budget for enumeration.
- A partial `check` at a lower `enum-bits`.
- The `abs`, `k` and `diff-start` receipt fields.
- The `ingot4-proofs` program and every chip claim: this crate names no chip.
- Feeding `hw-adequacy-v1` rows to `ca-assurance-report` (a follow-up of slice A1).

## Running

```bash
cargo test --locked -p hw-proof
cargo clippy --locked -p hw-proof --all-targets -- -D warnings
```

## Mutation adequacy and vacuity (VER18 7.6, slice A1)

A receipt of UNSAT rows shows each claim *can* fail (the controls of 7.2); it does not show that the **claim
set** would notice a wrong gate anywhere in the design. The `mutant`, `adequacy` and `vacuity` modules are the
generic part of that check. A chip's program supplies its claims and netlists and writes the receipt
(`ingot4-proofs gen-mutation`).

| Module | What it does | Verdicts it can give |
|---|---|---|
| `mutant` | one single-site edit of a flat netlist, id `<site>/<operator>` (`c17/in1-invert`, `f3/drop-reset`, `oy[0]/const1`) | none: it generates and applies |
| `adequacy::ClaimDetector` | runs one claim against a mutant: enumeration or a seeded sample first, the solver second | killed (replayed), holds, inconclusive, failed |
| `adequacy::judge_mutant` | cheapest first over the claim set, then justifies a survivor | killed by claim C by method M, equivalent by form F, gap, unknown |
| `adequacy::justify` | the equivalence forms, strongest first | `dead`, `exhaustive`, `sat-equal`, `inv-equal` (all checked); `abs-equal` (tested) |
| `vacuity` | invariants, start sets and lockstep runs | satisfiable / falsifiable / reset image / walk; witnesses; lockstep difference |

A timeout is `unknown`, never a kill; a survivor with no justification is a **gap** and is never relabelled.
`abs-equal` is a seeded lockstep run on the cycle model: it is `tested`, not `checked`.

Round-two hardening of the same slice:

* `inv-equal` asserts `Inv(s) OR Rst(i)` (a state outside the invariant is allowed only where the input
  resets the machine), records the digest of the predicate it asserted, refuses an invariant with no model,
  and takes several invariants (`JustifyCtx::invs`), the first under which the mutant is equal being cited.
* Every `equivalent` line prints its rung (`exhaustive`, `checked` or `tested`); the table digest is over
  the sorted lines; the original and the mutant are compared for interface shape before they are zipped.
* `invariant_vacuity` tests falsifiability **per conjunct**, fails a walk that visits fewer than two states,
  and skips (and counts) a clock for which 64 draws find no input inside the environment. The lockstep
  draws the same way and records the resets it applied and the states it visited.
* `start_set` also reports `clock-<k>` for a netlist claim (information, not a requirement).
* `labels::mutation_label(stride, checked)`: a sampled run never says "every single-site mutant".
* `Refinement::wrapped()` and `LABEL_REFINE_WRAPPED`: the machine of a refine claim is a client-built wrapper
  around a model; the row says so and is not a basis for `gate.isa-equivalence`.

## Mutation operators

| Operator | Edit |
|---|---|
| `kind-*` | the gate becomes its same-arity dual (AND/OR, NAND/NOR) |
| `compl-*` | the gate becomes its complement (AND/NAND, OR/NOR, XOR/XNOR, BUF/NOT) |
| `mux-swap` | the two data pins of a MUX2 are exchanged |
| `in<p>-invert`, `in<p>-const0/1` | an inverter or a constant on input pin `p` |
| `d-invert`, `drop-reset`, `drop-set` | a flop's `D` inverted, its reset or set pin tied inactive |
| `const0`, `const1` | a flop `D` or an output bit tied (also the output-dependence check) |
