# Changelog

All notable changes to the `hw-proof` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

### Added
- **Brick claims (ING05 section 2, slice K1b)**: the new `brick` module and the `BrickError` type.
  * The brick id family `gate/brick/<name>/<slug>/<obligation>` with the receipt chip token `brick`.
    The engine already accepted it (`check_job_list` requires `gate/<chip>/`, and `brick` is a valid
    chip token); what is new is the rule that a claim of chip `brick` carries a `BrickTag` whose
    prefix its id extends, and that no other chip's claim carries one (`HW10` otherwise).
  * `Claim::with_brick(BrickTag)`; `Row::brick`. A row of a brick claim ends with the brick trailer
    (`... kind <k|block> bounded <n|-> cites <ids|-> brick <name> v<N> params <canonical> contract
    <sha256:hex|->`). A brick row of the slice-1 shape (no kind) prints the kind `block` so that the
    trailer is never half there. Rows of every chip without a brick are byte for byte what they were.
  * The `brick-claim` line (key, module digest, brick kind `comb`/`seq`, required row ids, `claim-sha`)
    and the `brick-cite` line (key, citing module, `claim-sha`, relied ids; no method, verdict or CNF),
    with `ClaimLine`/`CiteLine` `render` and `parse`, `derive_claim` (what a generator writes) and
    `verify_claims`/`verify_cite`/`verify_chip_cites` (what `check` recomputes), `with_lines`.
    `claim-sha` is the SHA-256 of the listed rows' receipt lines in id order.
  * A strict, bounded reader for whole receipts (`brick::parse_receipt`, `parse_row_line`): every
    malformed trailer, `brick-claim` and `brick-cite` position is a typed `BrickError`, none panics.
  * `Claim::with_model_files(&[(name, bytes)])` and `brick::spec_source_of_files`: the `spec` digest
    over a list of model files, sorted by name and framed with each name and length. The
    single-string constructors are unchanged, so every existing receipt keeps its `spec` digest.
- Tests `tests/brick.rs` (round trips, refusals, damage at every word and byte) and
  `tests/brick_fixture.rs` (regenerates the committed fixture read by `ca-assurance-report`).

### Review round 2 (ING05 K1b)
- **Minimum reliance (M2).** `verify_cite` also requires `relies` to include what the kind needs
  (`minimum_reliance`, `BrickError::RelianceBelowMinimum`): `comb`, `<P>/miter`; `seq`, a reset row, a
  functional step row and every invariant base and step. `VerifiedClaim` carries `rows`.
- **Params have no forbidden word (M1)**: `params_grammar` splits the whole string on `=`, `;` and `_`
  as well as `. / -`.
- **Exact-id pairing (L1, L5).** `<S>/base` pairs with `<S>/step` by exact id; a `step-equiv` row must
  cite each base **and** its step and a reset row; a block `.../miter` is the functional row of a `seq`
  brick only as a `sat-drat` row; `bounded` goes with the kind `bmc` and its label and agrees with it.
- **Caps (L4).** At most 256 brick receipts in `verify_chip_cites`, 4 MiB per receipt in
  `parse_receipt`; duplicate keys and the step check use `BTreeSet`s (near-linear). The dead
  `ids.is_empty()` branch of `id_list` is gone.
- **Tests.** One isolating test per refusal that had survived (each asserts the error and was proved
  by deleting its check once: 65 deletions, every one killed; one needed an extra case); the vacuous
  blank-line assert of the chip-receipt test is fixed; the shared damage corpus (`tests/brick_fixture.rs`)
  now also damages params, id lists, versions, rows of every Ingot-4 shape (refine,
  reset-second-form, invariant, collapsed forms, a hand-built bmc row), the characters `"` `\` tab CR,
  the line and cites caps, and whole receipts (header, chip, budget, section order, chip rules);
  `survivors.txt` is regenerated. `effect_certificate.json` regenerated.

### Review round (ING05 K1b)
- **The row reader takes the committed Ingot-4 receipts again (H1).** `brick::parse_row_line` had
  refused the refine rows of `cpu.txt` (`method sat-drat k 2`). `k` is now checked after the method:
  an induction row needs `k >= 1`, other rows may carry a `k` up to `u32`. A test reads both committed
  receipts (36 and 12 rows) through this reader and the report's.
- A `comb` claim now requires every row of its key to be a block row (M1), and a `seq` step row must
  cite **every** invariant base (M4). `claim-sha` is now over `brick-claim-sha 1`, the kind, and the
  listed rows (M4), so a pinned digest commits to the kind. The doc of `required_ids` (now public)
  states that completeness comes from the receipt's own rows and that K1a must take the kind and the
  invariants from the registration.
- **One value grammar per head field (M3)**, applied by this reader and by the report's: ids, digests,
  numbers, `domain`, the `iface` shape (up to 4096 bytes), `collapsed`, `control`, `label`, the cites
  list (at most 256 ids), and the `budget`/`enum-bits`/`chip` lines. The 25-field list is now the
  writer's own table (`receipt::ROW_FIELDS`, used by `Row::render`), not a third copy.
- Refused on read as well as at generation (L4): brick ids with empty segments or more than 16
  segments, and a `gate/brick/` row without the brick trailer. `brick-cite` lines are strictly
  ascending, no key twice (L6); one key may not be claimed in two pinned brick receipts (L3).
- `spec_source_of_files` is domain-separated from the string API (it starts with the byte `0xFF`) and
  takes canonical relative names (L5).
- New: `gen_brick`, `check_brick`, `BrickSpec`; `with_lines` validates what it inserts;
  `CiteLine::{render_with_verb, parse_with_verb}` for the lock line of K1a; `required_ids`,
  `brick_id_grammar`.

- `verify_cite` also requires `relies` to be closed under row cites (`BrickError::RelianceNotClosed`; `VerifiedClaim::row_cites`).

### Changed
- `Row` gains the public field `brick` (`None` for every existing producer).
- `receipt::{hex64, sha_id, known_label}` are `pub(crate)`; a new `plain_u64`.

## [0.3.0] - engine slice 3: `refine` and the second form of `reset`

### Security
- **Memory-port rule bypass (MEDIUM, found by security review, with a proof of concept).** The netlist-side rule of VER18 5.6 (the cone of a memory port holds no data input of its own clock) was checked only against the inputs the claimant *declared* with `Refinement::data_input`, and nothing forced every input to be classified. A claimant could declare a spare pin the data input, leave the real ROM byte unnamed, and pin that byte to 0 with an `Env`: the result was a `LABEL_REFINE_OBS` row for which `supports_isa_equivalence(&["addr"])` was true although `addr` depended combinationally on the ROM byte. Two fixes. **Engine:** a claim that observes a memory port must classify every input port exactly once, with the new `Refinement::control_input` or `data_input` (`HW10` for an unclassified port, a port declared both ways or twice, or an unknown name; the clock pin is exempt; a claim without a memory port may declare control inputs, which are validated, but need not). The receipt row grammar and the golden receipts are unchanged: the control set is the input ports minus the row's `data=`. **Consumer:** `Row::supports_isa_equivalence(required_memory, required_data)` now also requires a non-empty `data=` list containing every name in `required_data`, and refuses any row that carries an `Env` (an `Env` can narrow exactly the input the rule exists to expose). It is a per-row predicate that does not resolve citations: use it on rows from `gen` or accepted by `check`. **API change:** the method takes a second argument.
- **Second round: `Rst` as an `Env` by another name (MEDIUM, found by the security re-review, two proofs of concept).** The refinement assumes `NOT Rst(i_k)` at every clock, `Rst` could read any input bit including a declared data input, and `supports_isa_equivalence` never looked at `Rst` and accepted an empty `required_data` or `required_memory`. (1) A toy CPU that cannot execute any two-byte instruction, with a reset network that also fires on `rom[3]`, proved with `Rst = rst | rom[3]`, `K = 1`, `data_input("rom")`, no `Env`: `gen` succeeded and `supports_isa_equivalence(&["addr"], &["rom"])` was true. (2) The first proof of concept with its `Env` moved into `Rst = rst | rom[2:0] /= 0` and the ROM byte declared a control input: true for an empty `required_data`. Two fixes. **Engine:** for a claim that observes a memory port, the cone of `Rst` and the cone of `Env` may hold no bit of a declared data input (`HW10`, "Rst reads bit ... of data input rom"), in the refine claim and in its second-form reset claim, which shares the `Refinement` (the second form now resolves the data inputs too). `Rst` and `Env` are the only input-reading predicates the obligations *assume*; `Boundary` and `Inv` read state only and are re-proved, `done`/`ext`/`obs`/`step`/`Init_A` are compared (an input with no `done_k` violates (a)), and class predicates only add witnesses, so none of those is restricted. A claim that observes no memory port is exempt (its row is never a basis). **Consumer:** `Row::supports_isa_equivalence` returns `false` when `required_memory` or `required_data` is empty: the consumer must name the cut memory's address and data ports. **Behaviour change:** callers that passed an empty list must name the ports; a memory-observing claim whose `Env` or `Rst` read the ROM byte is now refused at gen time (state it without a memory port, or drop the restriction). The receipt grammar and the golden receipts are unchanged: the row carries only the digest of `Rst`, so the rule is enforced by the engine in `gen` and in every `check`, not read from the row. Regression tests: `tests/refine_inputs.rs` (both attacks, on the new toy variants `PcNoSkipRomReset` and `AddrXorRomSpareRomReset`).
- **Third round: a control pin inside `Rst` (same class, closed before release).** After round two `Rst` could still read a *control* input: `Rst = rst | test` excludes `test = 1` from the refinement, which for a CPU whose conditional jump reads TEST leaves every taken-on-TEST branch unchecked, behind a row that only shows a digest of `Rst`. **Engine:** a third input class, `Refinement::reset_input(port)`. In a claim that observes a memory port every input is exactly one of data, control or reset (the clock pin is exempt), and the cone of `Rst` may hold bits of declared reset inputs **only** (`HW10`: "Rst reads bit ... of control input test, which is not declared a reset input"), in the refine claim and in its second-form reset claim; `Env` stays off the data inputs as in round two. **Receipt:** a refine row's `iface` gains `reset=<names>` between `data=` and `mem=` (sorted, in clear; part of `Row::consistent`'s grammar), and the reset names are in the `spec` digest. Refine rows are new in 0.3.0; second-form rows and the slice 1 and 2 golden receipts are byte-identical. **Consumer / API change:** `Row::supports_isa_equivalence(required_memory, required_data, required_reset)`: all three lists non-empty, and the row's `reset=` list must equal `required_reset` exactly (as a set), so a pin smuggled into `Rst` by declaring it a reset input is refused by a consumer that names the real reset pin. **Migration:** `control_input("rst")` becomes `reset_input("rst")` in memory-observing claims; callers pass the reset pin names. Left to the consumer: the *function* of the named reset pins (`Rst` must be satisfiable and falsifiable, so for one one-bit pin only its polarity). Regression test: `an_rst_that_reads_a_control_pin_is_refused_at_gen_time_or_by_the_predicate` on the toy variant `TestPinReset`.
- **Fourth round (LOW and INFO, security re-review).** Classes are given per port, so a two-bit `rst` port could hide a TEST-like pin in `rst[1]` while the row still said `reset=rst`. In a claim that observes a memory port a reset input is now **one bit** (`HW10`, "reset input rom is 8 bits wide"); naming the reset pin names exactly the input the refinement may leave out. And the netlist's **input** ports are now bounded by `max_refine_ports` like its output ports (`HW01`), in both forms, before any declaration is matched against them (the classification costs ports times declarations). Tests: `tests/refine_inputs.rs` (`the_input_ports_are_bounded_like_the_output_ports`, and the ROM byte declared a reset input is now refused at gen time).
- `Rb::build` (the `refine` obligation builder) now runs, after the last call into claimant code, the same four structural checks as `Miter::build` and the transition builder: free-variable count unchanged, netlist prefix intact, nodes ordered, no returned edge outside the graph (`HW10`). Unreachable through the public `BvDomain` API; unit-tested with a crate-private hostile `MachineObj`.

### Added
- `Refinement::control_input`, `Refinement::reset_input` and `tests/refine_inputs.rs` (see Security).
- `refine` claims (VER18 5.6): `Claim::refine(id, &r, inv_id, reset_id)`, one row of kind `refine` with `k <K>`. K copies of the cut transition with fresh inputs per clock, the instruction length computed on the specification side, and one CNF with the obligations (a) completes within K, (b) every Boundary and Inv conjunct at the end, (b') no mid state is a boundary (K > 1), (c) every abs field commutes with `step_A`, (d) every observed output port at every clock `1..c`.
- The vocabulary (`refine` module): `Machine` (a new trait, not `Spec`: `step`, `init`, `ext`, `done`, `obs` and optional class predicates, each generic over `BvDomain` and each handed all K clocks so that the engine checks its cone for causality), `AbsMap` (a declarative wiring table: fields, control bits, don't-care bits), `FieldDef`, and `Refinement` (Boundary conjuncts by name, Inv conjuncts, Env, Rst, port classes, data inputs, K), shared by the `refine` claim and its second-form reset so that both are built from the same edges.
- The second form of `reset` (5.3): `Claim::reset_second_form_of(id, &r)`: from any state with `Rst`, one clock reaches `Boundary and Inv and Init_A(abs)`. It was `HW10` before.
- Structural checks, each `HW10`: completeness and coverage of abs, a D bit in the cone of abs, causality of `done_k`, `ext` and `obs_k` (`obs_k` may read clocks before k only), `Init_A` reads no input, the netlist-side rule that the cone of a memory port holds no data input of its own clock, Env and Rst read only inputs, Boundary and Inv read only state, every output port classified exactly once (`observe_memory`, `observe`, `ignore_output`).
- Controls (7.2): the first-kill netlist mutation (plain catalogue order for `refine`; reserving order plus the reset-network edit for the second form) and one per-conjunct control for (a), each Boundary conjunct, each Inv conjunct, (b'), each abs field, each observed port, and `Init_A`. `conj-controls k/n` is recorded. Boundary-only conjuncts are listed individually in the receipt (`bonly=`).
- Receipts: kinds `refine` and `reset-second-form`; an `iface` grammar for them (`K`, `boundary`, `bonly`, `inv`, `abs`, `rst`, `env`, `init`, `mach`, and for a refine row `ext`, `done`, `obs`, the port lists `memory`, `optional`, `ignored`, `data`, `reset`, and `mem`); labels `LABEL_REFINE_OBS` and `LABEL_REFINE_NO_OBS` (a claim that observes no memory port); `Row::supports_isa_equivalence(&[required memory ports])`.
- Citation closure: a `refine` row cites the rows of its `invariant` claim and its second-form `reset` claim, which must be in the same job list and pass in the same run with equal `inv`, `rst`, `env` parts (and, for the second form, equal `boundary`, `bonly`, `abs`, `init` and `mach`). `closure`, `gen`, `check` and `rungs` resolve it the way they resolve slice 2.
- `Limits::{max_refine_k, max_refine_ands, max_obs_ports, max_cases, max_refine_ports, max_refine_solves}` with ceilings validated as `HW01`.
- Tests: `refine` (the correct toy machine, every 5.6 bad example, every structural check, vacuity, limits), `refine_citation` (closure, `iface` mismatch, M-relax of each `Inv` conjunct, hand-built hostile rows, conjunct controls), `refine_fuzz` (random cell edits and random claim shapes against an explicit-state oracle on `hnl_flat::Machine`), `refine_hostile` (machines and predicates that misbehave: wrong shapes, domain faults, over-budget graphs, answers that change between calls), `slice12_golden` (slice 1 and 2 receipts byte-identical to the text printed before this slice). The toy designs are in `tests/common/toy.rs`.
- Follow-ups of the slice-3 re-review (N1, control kind, S7, skip vs refuse, N2, N3, security INFO): a refine or second-form `Bad` that folds to the constant false is labelled `constant-fold` again (VER18 6.6; the comment that said it has no control was wrong: the first-kill candidates come from the netlist's cone, so a mutant un-folds it); a second form whose first kill is the whole reset network says `sat-reset-network` (tested on two `DFF_R` flops with `Inv !(x0 & x1)`); the refine first-kill candidates exclude the next-state logic of don't-care flops (the flop mask was all-true), closed over the flops the cone reaches when K > 1, with tests built so that a dbg-only cell and a D flop's cell sort first (each restriction removed, a test fails); a first-kill candidate that does not apply, import or keep the interface is an internal error again (as in `invariant`), not a candidate that is skipped; a machine that answers differently when a control is built is refused (the digest comparison in `attempt` is now killed by a test); VER18 14.5 open question 5 says `mach` digests a second `step_A` call when K > 1; the netlist import and HNLF errors of `obligation_cnf`, `prove`, the invariant engine and the candidate imports are echoed, not printed (a control character in a port name of a directly built netlist).
- Coverage restructuring (same behaviour, fewer unreachable arms): the three replay guards (non-vacuity, counterexample, control) are each one test of the solver's formula, the graph and the concrete engines together (`&`, one verdict); `Conc::holds` and the citation shape test are branch-free expressions; the first-kill candidates that did not apply, import or keep the interface are left out of the list instead of refused (the catalogue makes none); the `ConstantFold` collapse is no longer computed for a refine or second-form claim (a `Bad` that folds to false has no control and is refused `HW06` first); the replayed point's shape is no longer re-checked (`Rb::decode` makes it, and `run_clocks_out` refuses a state of the wrong length). The messages of the merged guards changed: `the solver's counterexample does not replay: ...` and `the control is SAT but its model does not replay: ...`.
- Coverage of the new code (llvm-cov `report`, own numbers, instrumented debug run of the whole suite, after the review fixes): `refine_prove.rs` lines 99.2 percent (13 of 1665 missed), branches 99.5 percent (1 of 184 missed); `refine.rs` lines 95.3 percent (no branches); `receipt.rs` lines 98.4 percent; `induct.rs` lines 97.6 percent, branches 95.4 percent. No `#[coverage(off)]` and no excluded code. The arms that were only re-checks of a claim's own code through crate-private access are gone: a `BvDomain` function can only append AND nodes to the graph its domain owns, so the variable count, the netlist prefix, the node order, the foreign-edge and the state-bit-not-mapped checks (and the second AND budget after the build) are unreachable by construction and were removed, each with a comment saying why. (The pre-push security review asked for the first four back in `Rb::build` as defence in depth; see Security above. They stay unreachable through the public API and are tested through a crate-private hostile machine.) The guards that remain reachable are tested: a specification that means one thing to the graph and another to the concrete engines is the `refine_cover` sweep (a constraint or a `step_A` that flips in the concrete domain only, armed after `n` concrete evaluations, for every `n`). The uncovered lines left are `Conj::Init => {}` and the two constant arms of `reset2_conj_bad`, the import error of a netlist `hnl_aig` refuses after `hnl_flat` wrote it, and the second form's non-collapsed label (a second-form obligation the propagation check does not refute).

### Review of slice 3 (soundness review and security review)
Every item below has a test in `tests/refine_review.rs`; the mutants named are the ones the review used, each applied to the source by hand and run against the suite (see "Mutation results" below).
- **B1 (blocking).** The second form was not tied to the machine or to `Init_A`: a second-form reset built from another machine with the same field layout was accepted. Both `iface`s now carry `init=<Init_A digest>` and `mach=<digest of the model source, the fields and step_A at clock 1>`, and the closure compares both. The refine build now calls `init` once too; the second form calls `ext` and `step_A` at clock 1 once each; for K > 1 the refine build makes one more `step_A` call on `ext_1` (the digest must be the same function in both forms).
- **S1.** The per-conjunct control is the real loop with conjunct j flipped (`OR_i bad_i(flipped = i == j)`), not conjunct j alone, for `refine` and for the second form: a conjunct the real loop leaves out is left out of its control, which is then UNSAT (`HW06`).
- **S2.** The ports are in the `iface` in clear (`memory=`, `optional=`, `ignored=`, `data=`, sorted, escaped by `id_token`), and `Row::supports_isa_equivalence(required_memory)` reads them. **API change:** the method takes the memory port names a client requires.
- **S3.** `Row::consistent` ties the refine labels to `Refine` rows, the memory label to `mem >= 1` (and the no-observation label to `mem = 0`), the refine `iface` grammar to `Refine` and `ResetSecondForm` rows and to no other, `K=` to `k`, and `ext`, `done`, `mem` to refine rows only. `supports_isa_equivalence` calls it and is false for a constant-folded row.
- **S4.** A Boundary or Inv conjunct that reads a bit declared don't-care is `HW10`.
- **S5.** Tests that kill the three surviving mutants: `AccOutGlitch` (M2: (d) guarded by `c = k`), `RomFifteenBug` (M5: `Env` at clock 1 only), `ZNoReset` (M8: the second form never checks `Inv(d)`).
- **S6.** `conc_eval` shape-checks `ext`, `done`, `obs` and `step` before indexing; a mismatch is `Failure::Internal` (was an index panic).
- **S7.** The first-kill candidates of a `refine` claim come from `catalogue_in` over the cone of the flops plus the observed ports (new `mutate::cone_of_flops_and`).
- **Security.** `conj_name` goes through `echo` (MEDIUM). The HNLF and import errors, which quote a netlist name, go through `echo` too: a hostile port name reached a message with a forbidden word. Scans in `plan` are hash sets and stop at the first duplicate; the abs map is bounded by the state width before it is scanned; `AbsMap::field_range` is not collected until it has been bounded (a range of `usize::MAX` bits costs a comparison); one `Template` per conjunct; the netlist's AND count is checked before it is cloned; `spec` and `mach` are length-prefixed; the Env id and every listed name go through `id_token`; `max_refine_ports` and `max_refine_solves` (the solves are counted and refused before the first one).
- **Nits.** `Machine` methods return `Result<_, String>` (an `Err` is `Failure::Internal`, text through `echo`). `obligation_cnf` on a refine or second-form claim is refused (`HW10`). The "realisable" flag on a SAT counterexample (VER18 5.6) is **not done**: it needs the netlist's ROM address cone to be inverted and is listed under "Not done".

### Mutation results
Each mutant was applied to the source, the named test run, the source restored. KILLED: the test fails.
M1 drop every `Conj::Port` from the real loop (refine): KILLED (`refine::the_correct_toy_machine...`, `HW06`). M8b the second form never checks `Inv(d)` (loop filter): KILLED (same test). M2 (d) guarded by `c = k`: KILLED (`an_observed_pin_wrong_only_at_clock_one...`). M5 `Env` at clock 1 only: KILLED (`env_is_asserted_at_the_second_clock_too`). M8 `Inv(d)` never violated in the second form: KILLED (`a_reset_that_breaks_only_an_inv_conjunct...`). B1 the closure does not compare `init` and `mach`: KILLED (`a_second_form_with_another_*`). S2 required ports ignored, S2b ports not in the `iface`, S3 label versus `mem`, S4 D bits unchecked, S6 no concrete shape check: KILLED. S7 the whole-netlist catalogue: **SURVIVES** on the toy (its first candidate kills before any cell of the ignored output is reached); `the_first_kill_candidates_are_in_the_cone_of_bad` pins the function and the prefix.

### Changed
- `induct::run_clocks` now wraps `run_clocks_out`, which also compares the netlist's **outputs** on the two engines (needed for (d)). This is a behaviour change for the slice 2 replays too: a counterexample or control model of a `step`, `invariant` or `bmc` claim is now also checked for equal outputs, and a disagreement is an internal error. No existing test or receipt changed (the receipts of slices 1 and 2 are byte-identical, `tests/slice12_golden.rs`).
- `induct::instantiate` is `instantiate_both` plus a slice; `Template`, `io_over`, `cone_nodes`, `cone_inputs_within` and `eval_pred` are `pub(crate)`.

### Not done
- The "realisable" flag on a SAT counterexample (5.6: the two addresses differ, so a real ROM could supply the stimulus).
- The case split by instruction class (11.2): classes are witnessed non-vacuous (`HW07` for an empty one) but the miter is not split.
- The `M-relax` and `M-spec` controls as engine-run controls, and the cycle-simulator replay.
- A first-form `reset` with a non-empty don't-care set stays `HW10`.

## [0.2.0] - issues #20803 and #20804

### Security (review at push, after merging main's enumeration work budget)
- `prove`, `calibrate` and `obligation_cnf` refuse a block claim stated under more than `Limits::max_conjuncts` invariant conjuncts (`HW01`) before any miter is built. Before, only `gen`'s job-list check and the transition path bounded them, while every conjunct costs a cone digest per predicate build and a concrete call per enumerated word. Pinned by `prove_refuses_a_block_claim_over_the_conjunct_limit`, which fails without the check.
- `rungs` documents that it is advisory for hand-built rows: a row does not record its invariant's conjunct count, so the audit checks only the conjuncts a citing row names. Rows from `gen` cite every row of the target job.
- Merged with main's `MAX_ENUM_WORK`/`enum_work`: every enumeration in the crate (two call sites, both in `prove`) is behind that budget, and the transition path never enumerates.

### Added
- `reset` claims, first form (VER18 5.3): `Claim::reset(id, src, &rst, &init)`. The second form and a non-empty don't-care set are refused (`HW10`).
- `invariant` claims, 1-induction over a conjunct set (5.5): `Claim::invariant`, `with_conjunct(name, &p)` or one `with_predicate(&p)`. A `base_j` and a `step_j` row per conjunct; every step row uses the whole conjunction as its premise and no row assumes another conjunct on `d(s,i)`; `iface` carries the digest of the conjunct set.
- `bmc(N)` claims: `Claim::bmc(id, src, &rst, n)`; rung and label `bounded(N)`, below `checked`; `N` at most `Limits::max_bmc_depth`.
- Citation closure (8.8): `gen` emits a comb or step claim stated under an `Inv` only when the cited `invariant` claim and its `reset` claim are in the same job list and pass in the same run, with equal `inv` and `rst` `iface` parts; the citing row carries `cites`. `closure`, `Closure`, `Refusal`, `rungs` (a citing row ranks no higher than its weakest cited row).
- Receipt trailer ` kind <k> bounded <n|-> cites <ids|->` on rows of a new kind and on citing rows; `RowKind`, `Row::{kind, bounded, cites}`, `Method::Induction`. Slice-1 rows are byte-identical, so the chip client's receipt is unchanged.
- `Mutation::ResetNetwork` (every reset pin flipped at once) for reset, base and bmc obligations; `mutate::cone_of_flops`.
- `Limits::{max_conjuncts, max_bmc_depth, max_state_bits}` with ceilings validated as `HW01`.
- Tests: `reset`, `invariant`, `vacuity`, `citation`, `receipt_rows`, `transition_hostile`, `fuzz` (400 random designs against explicit-state BFS on `hnl_flat::Machine`), and unit tests in `induct` and `receipt`; an ignored measurement test (32 flops, 32 conjuncts, then `bmc(32)`).

### Fixed (review of 0.2.0)
- The citation closure compared the `inv` and `rst` parts of `iface` but not `env`: a step claim could cite an invariant proved under an `Env` it did not state (or the reverse). The closure now requires `env` equal (both absent or both the same digest) against every cited row, invariant and reset rows alike (`HW10`).
- `gen` no longer panics when a citing job precedes a failing job that precedes the cited job; the first failure of the job list is returned before any citation is resolved.
- `closure` refuses a job list with duplicate row ids; a comb-equiv claim stated under an invariant is `HW10` (`RowKind::CombEquiv` is removed: it could never be emitted).
- `Row::render` refuses rows whose method, kind, `k`, `bounded`, citation and label contradict each other; `rungs` trusts a cite only to an existing reset or invariant row other than itself and is linear in the number of rows.
- `Env` is checked to read no state bit at every clock of a `bmc(N)` unrolling.
- New control kind `sat-reset-network` in the receipt's `control` field when the whole reset network flip was the killing control.
- Dead guards removed by construction (fail-closed values in place of unreachable errors); a conjunct added to a claim that states no invariant is ignored.

### Fixed (found by the Ingot-4 reset claims)
- A reset obligation on a design with many cells in its cone failed with `HW06` ("no control") although the design was correct.
  - The candidate list is capped at `max_candidates` and lists the cell edits first, so the flop edits and the whole-reset-network candidate came last and were cut off.
  - A reset on `DFF_R` flops cannot be broken by a cell edit in the `D` logic, because the reset pin overrides `D`. Only a flop edit, a reset-network edit, or a cell in the reset path can change it. Ingot-4's 16 x 4 register file (64 flops) hit this.
  - The reset, base and bmc obligations now use `mutate::catalogue_in_reserving`. It reserves up to half the list for flop edits, and the caller reserves one slot for the reset-network candidate. The cell edits keep at least the other half, so a design with very many flops cannot starve them in turn.
  - Comb, step and invariant-step obligations keep the plain order, `catalogue_in`.
  - A list strictly under the cap is unchanged either way.
- Test `crowded_cone`: a ring of 40 `DFF_R` flops whose cone holds over 256 cell edits. It covers the reservation, its half-cap, the plain order for step obligations, and a reset claim that now finds its control.

### Added (for clients)
- `compare(committed, regenerated)`: the comparison half of `check`, now public, so a client can test many tampered receipts against **one** generation, with no second copy of the diff or its message hygiene. `check` is unchanged: it is `gen`, then `compare`.

### Tests (review)
- `review_slice2` (latch scenario, reordered failure, module check, duplicate ids, wrong-kind citations, exact collapse fields, conjunct sets, 22 forged row shapes, rung scale), wider `fuzz` (240 rounds, 1 to 5 flops, `DFF_R`/`DFF_S`/`DFF_RS`, random `Env` and `Rst`, 1 to 3 conjuncts, random init, a citation scenario, tallies asserted), hostile symbolic predicates (foreign edges, diverging forms, later-clock state reads, predicate drift), more unit tests in `induct`, `receipt`, `labels`.
- Coverage (llvm-cov, own numbers): lines 97.47 percent, branches 95.15 percent (38 of 784 missed).

### Fixed (second review of 0.2.0)
- **Citation closure.** `closure` emitted a citing claim whose cited invariant claim had been refused for a duplicate row id (a `bmc` claim named like the invariant's base row): the citation was resolved against the cited job's `prove` result, not against what was emitted. Now (VER18 8.8, 14.4):
  - the job list is checked before anything runs; two claims that could emit the same row id (known from the claims' shapes, `planned_row_ids`) are an error of the **whole list** (`HW10`), like a duplicate claim id. `closure` returns `Err` for it rather than refusing the later job;
  - `gen`, `check` and `closure` share one resolver (`receipt::resolve`): a least fixed point over job positions, so a job is emitted only after the jobs it cites are in the emitted set, and a refusal of a cited job (its own failure, a citation that does not close, a row that is unplanned, repeated or unprintable) refuses every job that rests on it, transitively. A citation cycle emits nothing;
  - the emitted rows are audited before printing (unique ids; every cited id an emitted reset or invariant row with equal module, `inv`, `rst`, `env`); a violation is an internal error.
- `Ob::build` refuses (`HW10`) an obligation that needs `Rst` and has none, and a reset claim whose `init` is not one value per state bit. The first used to default to the constant FALSE, which makes the constraint set unsatisfiable (the passing direction); the second defaulted a missing bit to `false`. The concrete replay counts a state bit with no intended value as violated.
- The message of a predicate drift caught on a control build says so (`the build of a control does not reproduce the predicates the obligation was solved with`).

### Tests (second review)
- `tests/closure.rs`: the reported job order and all 24 permutations; every order of a closed list and of a list with a failed cited claim; a citing claim under a strictly stronger `Env` against an invariant inductive without one (refused: exact digest equality, VER18 14.4); a citing claim whose `Rst` reads a state bit; a property test over 240 random job lists with an oracle written against the rows alone (every emitted citing row's cited rows are in the emitted set with matching kind and `iface` parts; a job that passed its own gates is emitted exactly when its citation closes; `gen` and `check` agree).
- `receipt` unit tests: transitive refusal, cycles, self citation, each way a passing job can fail to be emitted, every clause of the audit, the planned row ids against `prove`.
- `induct` unit tests for the refusals above and for the direction of every remaining default; `transition_hostile`: a predicate that flips during the controls, swept over every flip point of a run.
- `fuzz`: 300 rounds; half of the designs are shift chains; predicate sets derived from the oracle's reachability (exact, loose supersets that are true and not inductive, the states within `r` clocks of reset); bmc depths on the oracle's first-violation depth and the one before; every tally a lower bound at about half the observed count. Verified to fail against a bmc that drops its last clock (both ways of dropping it).
- Coverage (llvm-cov, own numbers): lines 97.64 percent, branches 95.35 percent (38 of 818 missed).

### Fixed (third review of 0.2.0)
- **An assumption without a citation.** `with_conjunct` / `with_predicate` accepted any claim; on a step claim the miter assumed the predicate and the row said nothing of it (`inv -`, `reset -`, no kind, no cites, plus an `/exhaustive` row with `domain restricted:` and no id). **API change:** `Claim::invariant` and `Claim::bmc` now return `PredicateClaim`, the only type with those two builders (it derefs to `&Claim`; `into()` gives the `Claim` a `Job` holds). Independently, a block claim with a predicate and no cited invariant is `HW10` in `prove`, `obligation_cnf`, `gen`, `check` and `closure`; `Row::render` requires an `inv=` part in `iface` exactly when the row is an invariant or bmc row or cites, and a `restricted:` domain that lists the row's `env` and `inv` ids.
- **A predicate called twice could be two predicates.** `P(d)` in a step obligation and `Env` at the later clocks of a `bmc(N)` were further calls of the claim's code, and only the first call was digested. Each of `Env`, `Rst` and every conjunct is now called exactly once per build; the other instances are structural copies of that cone with its variables substituted (`induct::Template`). The cross-build comparison of block claims now includes the specification's compared bits (`PredicateDigests::spec`).
- `rungs` runs the per-row audit `gen` runs on its output and ranks a failing row `tested`: one reset row, a base and a step row per cited conjunct, equal module and interface, cited rows that cite nothing, at most 256 sorted cites. It is linear.
- Documentation: `conj-controls` is a self-check of the engine, always `n/n` on an emitted row, not independent evidence (README, `Row::conj_controls`, VER18 8.2 and 14.4). VER18 8.8 said "a comb or step claim stated under an `Inv`"; it is a step claim only.

### Tests (third review)
- `tests/single_call.rs`: both proofs of concept; predicates periodic in their symbolic call count (periods 2 to 7, every phase, invariant and bmc); a later-clock `Env`; call counts independent of the depth; a specification that differs between the proof and a control (swept over every build).
- `tests/citation.rs`: a reset claim under a narrower `Rst` than its citers (the comparison against the reset row, which no test reached); 14 hand-built citation shapes that `rungs` ranks `tested`; nine million cites in under five seconds.
- `tests/closure.rs`: 400 random lists on a counter with a spare input, with narrow reset claims and step claims that cite nothing; the oracle also asserts the `inv=` rule and the domain rule on every emitted row.
- `tests/fuzz.rs`: a stateful mode every round (each conjunct honest on one symbolic call in `period`, TRUE on the others): 300 runs, 259 refused on the build comparison, none accepted.
- Unit tests: the forged uncited claim through every entry point, every clause of the per-row audit, the domain grammar, `Template::over` and its two refusals, the UNSAT arm of the per-conjunct controls.
- `tests/refusal_arms.rs`: refusal arms reached through the public API: two unnamed predicates; an AND budget swept from 0 so that every place a transition obligation reads it refuses once (inside a predicate, at a derived predicate instance, at the end of the build), always `HW01`; a block claim whose invariant is over the budget. Unit tests: a graph swapped in place (the prefix check of `Miter::build`), a control candidate with another interface.
- Coverage (llvm-cov `report`, own numbers): lines 98.28 percent, branches 96.13 percent (33 of 852 missed). `induct.rs`: lines 97.78, branches 95.79 (8 of 190); `miter.rs`: lines 98.04, branches 96.97 (2 of 66). The report takes, per function, the best single instantiation (the library as the integration tests link it, or as the unit tests build it), so an arm only a unit test can reach counts as missed there: in `induct.rs` these are the builder's own re-checks (a variable added or the graph edited through crate-private access, a missing `Rst` or `init` that `check_claim` refuses first, a replayed point of the wrong shape), each said so in a comment. Taking the union of all runs, no branch of `induct.rs` or `miter.rs` is unexecuted.

### Fixed (security review of 0.2.0)
- The job-list check bounds its own work: an invariant or bmc claim with more conjuncts than `Limits::max_conjuncts` is refused (`HW01`) by `gen`, `check` and `closure` before any row id is planned (planning builds two strings per conjunct), with the same limit `check_claim` applies when the claim runs. Test: `citation::a_job_list_whose_invariant_has_too_many_conjuncts_is_refused_before_planning` (with the guard disabled, `closure` no longer refuses the list: the test fails).

### Changed
- `Claim::inv: Option<..>` became a conjunct vector; `with_inv` still sets the first conjunct, `with_inv_conjunct` adds more. `iface` is now `K=<n>[,env=..][,inv=..][,rst=..]`.
- `gen` no longer refuses every claim that carries an `inv` or `reset` (the unconditional slice-1 refusal): it refuses one whose citation does not close.
- VER18 gains section 14.4 (slice 2 notes) and inline fixes in 5.3, 5.5, 8.2 and 8.8.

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
