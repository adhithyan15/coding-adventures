# Changelog

## Unreleased (VER04y slice 9 soundness review, #21625)

- **Fixed: five edits of `two_byte` were recorded as equivalent although the claim refutes them.** The miter compares
  `isa_step` only; shared helpers also feed `done1` and `fetch_only`. Every equivalence candidate is now discharged in full
  and is equivalent only if the discharge accepts it.
- An edit the witness replay does not refute is now discharged in full before the netlist is asked. Netlist catches are
  comparisons at one point (`hnl-aig` `step64`), not the Warrant engine; their lines say `rung tested` and what the discharge said.
- The engine sample requires exactly W0818. Only W0301 counts as ill-typed; another refusal is a survivor.
- The catalogue is larger: `and`/`or` operands, every other parameter or field of the same type, calls to other models of
  the same signature. `swap-branches` is removed (it is the same function as `negate`). `dual` is parenthesised. A `match`,
  list or quantifier in a reached model is an error.
- Receipt format `ingot4-step-mutation 2`: total and well-typed counts, rungs, `inv=isa_inv` on equivalences that lean on
  the invariant. Totals: 5,730 edits of the catalogue, 56 ill-typed, 5,599 caught by the claim, 60 by the netlist, 15
  equivalent, no survivor. The sweep takes about 4 minutes on one core.
- **Fixed: a tool fault or a spent budget could be recorded as a netlist catch.** The netlist is now asked only when the
  discharge of the edited document answers `ok` or `W0820`; any other code is a survivor. The receipt does not change.
- A catalogue form with no edit (another binary operator, unary `-`, a projection, a non-literal or over-wide constant) is
  an error, not a skip. The builtin swaps (`bit_xor`, the `zext` width) are listed as not covered.
- The committed receipt is compared byte for byte by `check-step-mutation` only; the test of it is now structural, so the
  whole sweep runs once per build.
- API: `Discharge`, `FullDischarge`, `Engines`, `Outcome::Netlist`, `judge_witness`, `run_strided`.

## Unreleased (VER04y slice 9, #21625: mutation sweep of the Warrant `step` model)

- `gen-step-mutation` and `check-step-mutation` verbs, `src/step_sweep.rs` and `receipts/step-mutation.txt`: every edit of this catalogue
  of the Ingot-4 ISA machine (`code/specs/hardware/ingot4-isa.warrant`), 5,730 edits, 56 refused by the checker, 5,599 refuted by
  the document's own claim, 60 refuted by the CPU netlist (edits of helpers both machines share), 15 shown equivalent with a
  DRAT-checked certificate (13 `sat-equal`, 2 `inv-equal`), no survivor (figures of the catalogue as reviewed, the entry above). A budget that runs out is a survivor. Every 64th
  claim-refuted edit is also run through `warrant_machine::discharge_document` and must be refused.
- BUILD and BUILD_windows run `check-step-mutation`. New path dependencies: the Warrant front end, `warrant-bitblast`,
  `warrant-machine`; `bit-blaster`, `cdcl-sat` and `hnl-aig` move from dev-dependencies. No new third-party dependency is used in the repository; `regex` enters
  this program's lock file through the in-repository `grammar-tools`.
- `cpu::flat_top` is public.
- `check-flatten` reads the seven committed receipts: the new one names the `cpu/w12` netlist on a `mutation` line, so it is
  bound to the checked flattening like the others.
- No byte of the earlier receipts or of `evidence/` changes.

## Unreleased (#22657: `check-flatten` parser hardening, follow-up to A4 #22635 and A5 #22658)

- `check-flatten` now binds or refuses every `hnlf-sha256:` on a `claim` or `mutation` line. An identity under a key other than
  `netlist` or `module-sha` (claim) or `netlist` (mutation) is refused, naming the line kind and the key; a misspelled key such as
  `module-sha:` used to be skipped, so its identity was never held against a checked netlist. The identities written on a line
  must also be as many as the identities read, which refuses a second one glued onto a good value.
- A claim line may omit `module-sha` only in the receipt the caller expects to be the boundary receipt (and that has the
  `hw-boundary 1` header). Writing that header no longer earns another receipt the relaxation.
- API: `flatcheck::RECEIPTS` pairs each path with a `flatcheck::ReceiptKind`; `flatcheck::citations` and `cli::run_flatten` take
  the kind.
- `tests/flatten.rs`: negative tests per line kind, and the derived citation count is pinned to 8 (was `<= 12`).
- `required_capabilities.json`: each capability's justification lists every verb that uses it. No capability is added or removed.
- No byte of `receipts/` or `evidence/` changes.

## Unreleased (A5 part 1, #22228)

- `gen-boundary` and `check-boundary` verbs, `src/boundary.rs` and `receipts/boundary.txt`: `hw_proof::check_boundary` (one clock, asynchronous
  controls from `rst` alone) on all fifteen netlists the proof receipts cite, 30 rows (`method structural`, `rung checked` in the structural sense, `label assumes-the-boundary-checker`,
  vacuity per claim: the clock row iff no flop, the reset row iff no R/S pin). `check-boundary` regenerates the receipt byte for byte and requires the checked netlist set to equal the cited set.
  BUILD and BUILD_windows run it after `check-flatten`; `required_capabilities.json` mentions the new verbs.
- `check-flatten` now also reads `receipts/boundary.txt` (six receipts in `flatcheck::RECEIPTS`), so its netlist citations are bound to checked
  flattenings like the others. Its claim lines carry `netlist` and no `module-sha`, which is accepted only under the `hw-boundary 1` header.
- `tests/boundary.rs`: the committed receipt is current and covers every cited netlist; the six sabotages (gated clock, second clock, flop-clocked flop,
  flop-driven reset, data-driven reset, `AND(rst, NOT rst)`) refused on each of the ten sequential real netlists, each for its own asserted reason;
  `cited_netlists` collects every `hnlf-sha256:` token (module-sha and brick lines included); a plain DFF is vacuous on the reset row only; coverage in both directions; the verbs and their exit codes.
- `receipts/boundary.txt` regenerated: the only change is the new `label assumes-the-boundary-checker` field on each row. The module name is written through `escape_token`; the stale-receipt message comes from the new `evidence::compare_named(noun, verb, ..)` instead of string replacement.
- README: the physical-boundary section, what the structural rung word means, the corrected max-slew account, the documented ROM latency condition and the account of the max-slew warnings (from the Tiny Tapeout GDS run, not from
  `hnl-verilog-votes`). `receipts/blocks.txt`, `receipts/cpu.txt` and `evidence/hw-claims.json` are byte-identical.

## Unreleased (A4, #22227)

- New verb `check-flatten` (BUILD and BUILD_windows run it after `check-cpu`). It rebuilds the hierarchical
  HNL source of each flattened netlist the receipts cite, runs `hnl-flat-check` (an elaboration that never
  calls `flatten()`) against the netlist `from_netlist` produced, and binds every `netlist hnlf-sha256:`
  citation in `receipts/blocks.txt`, `cpu.txt`, `cpu-frame.txt`, `mutation.txt` and `mutation-sample.txt`
  (`claim` and `mutation` lines; an identity on any other line is refused) to a checked identity. 13
  netlists are checked, 134 citations bound. The `*_dbg_cut` netlists are derived by `dbg_cut`, not flattened: reported, not covered.
  Exit 0 ok, 1 refusal, 2 build or file trouble. No byte of `receipts/` or `evidence/` changes.
- `src/blocks.rs`, `src/cpu.rs`: the hierarchical source of each netlist is exposed (`Blocks::named`,
  `cpu::top_source`); the flat netlists are byte-identical to before.
- `src/flatcheck.rs`, `tests/flatten.rs`: the verb and 19 tests. New path dependencies:
  `hnl-flat-check`, `gate-netlist-format`.
- Evidence rung: tested. It narrows `tcb.hnl.from-netlist-correct` and does not discharge it.

A4 round 3: no change of behaviour; `hnl-flat-check` now ends `check` with `validate` and bounds elaboration work.

A4 round 2 (review fixes):

- The two `*_dbg_cut` netlists are no longer excused by their name. They are items of their own
  (`cpu/w8/dbg`, `cpu/w12/dbg`) recomputed as `dbg_cut` of the flat top that was just checked, and a
  receipt is bound to them only by their exact `(identity, module)`; any other identity under a
  `*_dbg_cut` name is refused. `dbg_cut` itself is still not covered by this check.
- The report prints, per netlist, how many primitives sit below a module instance and the depth
  (eleven netlists have none; only the two CPU tops nest, one level), and the summary says so.
- A claim line with a repeated `netlist`, `module` or `module-sha` key, or a key with no value, is refused.
- `tests/flatten.rs` reads `../hnl-flat-votes/results/*.json` and ties the records' identities to the
  checked netlists (its twin in `hnl-flat-votes` reads this program's receipts).

## Unreleased (assurance epic #22223, slice A3: #22226)

- Review round 2: `cnf_composition` now asserts the obligation count (28), that every committed `cnf` digest is tied to
  exactly one obligation, and that some obligation has constraint roots; a vacuous `contains` assertion was removed.

- **The CNF composition test (VER18 6.7)**: `tests/cnf_composition.rs` re-derives, for each of the 28 SAT
  obligations of `receipts/blocks.txt` (comb, step, reset and invariant rows; the three `refine` receipts are out
  of scope), the CNF gate by gate from the AIG (`hw_proof::obligation_aigs`) and requires it to equal the
  encoder's CNF as a multiset of clauses modulo the encoder's own node-to-variable map, which it first requires
  to be a bijection of the cone onto the variables; every clause is owned by exactly one gate and mentions only
  that gate's output and operand variables; the units are exactly the constant pin and the roots. The SHA-256 of
  the replayed DIMACS equals the `cnf` field of the committed row, so the CNF analysed is the one solved. The
  check is shown to refuse a missing, a duplicate, a cross-gate and a flipped clause (a manual one-clause mutation of
  the real encoder also failed it; no committed test does that). Rung: `tested`. New dev-dependencies `bit-blaster` and `cdcl-sat` (in-repository).
  No receipt, manifest or digest changed.

## Unreleased (assurance epic #22223, slice A1: #22224)

- **Mutation adequacy and vacuity (VER18 7.6)**: `gen-mutation` / `check-mutation` run every single-gate
  mutant of the 11 block netlists and the two CPU tops against the claim set of each netlist (cheapest claim
  first, a timeout is `unknown`, never a kill), justify every survivor (`dead`, `exhaustive`, `sat-equal`,
  `inv-equal`, `abs-equal`) or fail on a gap, and write `receipts/mutation.txt` (full) and
  `receipts/mutation-sample.txt` (every 16th mutant, the part BUILD checks) with the vacuity rows of the
  invariants, reset predicates, refinement start sets and output dependence. `gen-adequacy-evidence` /
  `check-adequacy-evidence` translate the full receipt into `evidence/hw-adequacy.json` (`hw-adequacy-v1`),
  separate from `hw-claims.json`: `ca-assurance-report` does not read it yet (follow-up).
- **A gap the audit found, and its closing claim**: `c96/in0-const1` (a register write enabled in phase 0)
  survived every claim of `cpu.txt`, because the boundary refinement compares instruction boundaries only.
  New `src/cpu_frame.rs`, verbs `gen-cpu-frame` / `check-cpu-frame` and `receipts/cpu-frame.txt`: a one-clock
  `refine` claim over any fetch phase whose frame (first byte of a two-byte instruction changes only `pc`,
  `phase` and `ir`) is derived from the ISA model, with the invariant "stack pointer is not 3 and phase 1 means
  a live two-byte first byte in IR". Both widths, 8 rows, UNSAT with DRAT certificates and controls.
  `receipts/cpu.txt`, `receipts/blocks.txt` and `evidence/hw-claims.json` are byte for byte unchanged.
- **Round three**: each `mutation` line names its claims as `id@<spec digest>` (the `spec` column of the claim's
  rows), and the sample cross-check compares them; the `inv-equal` detail is `under=<id>,inv=<hex>,rst=<hex>`,
  the `iface` digests of the cited invariant's rows; the invariant walk resets a machine that sits idle (`resets`
  column), which lifted the CPU walk from 247 to 4038 distinct states of 4096, and the floor is now 512
  (`WALK_FLOOR`, under half of the lowest observed value, 1248); the frame invariant no longer carries a weakened
  mode (the test builds its own predicate over `refinement_under`).
- Result of the full run: 0 gaps, 0 unknown. CPU W = 8: 6707 mutants, 6243 killed, 464 equivalent; W = 12:
  7191, 6727, 464. The 464 are 20 `dead`, 436 `sat-equal` and 8 `inv-equal` (no `abs-equal`: see round two).
- The audit runs on one thread (a threaded version needs a `thread:spawn` capability declaration; the
  receipts were byte-identical in both): sample about 90 s, full about 16 min. `required_capabilities.json`
  is unchanged.
- `tests/cpu_frame.rs`, `tests/mutation.rs`; README sections with the tables; `BUILD` and `BUILD_windows` run
  `check-cpu-frame`, `check-mutation --sample` and `check-adequacy-evidence`.
- **Round two (independent soundness review of A1)**:
  * The full receipt is now re-derived by BUILD as far as it can be: `check-mutation --sample` cross-checks the
    fresh sample against `receipts/mutation.txt` (identity, claims, whole mutant count, every sampled
    equivalent, byte-equal vacuity section). The manifest is written only from a complete full receipt (`mode
    full stride 1 offset 0`, valid `end` digest, `gaps 0 unknown 0`, no `FAIL`, full-run labels); a sample
    receipt is refused. A sample row carries its own label ("every sampled mutant (1 in N)").
  * `inv-equal` asserts `Inv OR Rst` and records the digest of the predicate; the CPU offers the stack-pointer
    invariant and then the frame invariant. The six mutants per CPU that were `abs-equal` are DRAT-checked
    `inv-equal` under the frame invariant, the CPU has no don't-care flop (the frame claim compares `IR`), no
    lockstep is offered to any netlist, and **every** row of the full receipt is `checked`. Every `equivalent`
    line prints its rung.
  * Frame claim: the invariant id is `.../frame/inv`; the rows carry `LABEL_REFINE_WRAPPED` (the machine is
    built here on the ISA model); the instruction length is the ISA's `done_1`; three specification classes
    (the `phase = 1` start among them); new tests (a phase-1 fault, the weak invariant, class and clock
    witnesses, 256-byte length agreement).
  * Vacuity: per-conjunct falsifiability, a walk must move, skipped clocks are counted, claims are looked up by
    id, dependence rows for every reset and reset-all claim (flops' `drop-reset`/`drop-set`), a group with no
    bits fails, `clock-<k>` and `case-*` witnesses are reported.
  * The per-mutant table digest is over the sorted lines. README and VER18 7.6 say what BUILD re-derives and
    what is by hand; the check names of 7.6.4 are the receipt's.

## 0.6.0 (review fixes, round 3)

Second security review of the evidence path (#20808). No verb and no byte of `receipts/` or `evidence/` changes.

- `BUILD` and `BUILD_windows`: `--check-hw-claims` gets `--receipts receipts/blocks.txt,receipts/cpu.txt`. The
  reader no longer lets the manifest choose its receipt files: it opens the pinned files only, and they are the
  two files `check` and `check-cpu` regenerate on the lines above. `--repo-root`, `--package-dir` and
  `--receipts` are all required by the reader now; the comment says why the four lines (`check`, `check-cpu`,
  `check-evidence`, `--check-hw-claims`) belong together and in that order.
- `README.md`: a new subsection, "What the reader's answer rests on, and what a release gate must run": the
  reader re-runs no proof, its result holds only for receipts that `check` and `check-cpu` regenerated in the same
  run, the attacks the pinned list refuses, and the four commands a gate must run (with no `--receipt` override).
  The example command has the new flag.
- `src/evidence.rs`: module documentation only (the three links of the chain and their order). The emitter
  already had the one-spelling rule for numbers that the reader now shares.
- Measured again (`-C instrument-coverage -Z coverage-options=branch`, `tests/evidence.rs`): `src/evidence.rs`
  98.4% lines, 96.6% branches.

## 0.6.0 (review fixes, round 2)

- `tests/evidence.rs` and a unit test in `src/evidence.rs` close the mutants the first round left alive: `bounded 0` on a
  non-bmc row, a row that names an `inv` or a `reset` and cites nothing, a cited row that itself cites (reached with
  the citing row first), and the plain-token charset taken on its own (`"` and `\`, which `token_ok` already
  keeps out of every receipt word, and the 256-byte cap). Every rule of the emitter (kind list, kind and method,
  bmc if and only if bounded, bounded N >= 1, the minimum assumptions, the `rungs` closure, the token charset,
  one spelling of a number) was reverted one at a time and the evidence tests fail each time. Measured coverage of
  `src/evidence.rs`: 98.4% lines, 95.5% branches.

## 0.6.0 (review fixes)

Review fixes for the evidence emitter (#20808).

- `src/evidence.rs`: a value copied into the manifest (id, module, domain, kind, inv, reset, collapsed, each
  cite) is a plain token (`[A-Za-z0-9_./:+-]`, at most 256 bytes), the reader's rule; the kind must be a known
  kind and must fit the method; `kind bmc` needs `bounded N >= 1` and no other kind may carry `bounded`; numbers
  have one spelling (no sign, no leading zero); `rungs` enforces the citation closure (a step-equiv row cites
  each invariant base with its step and one reset row, a refine row the same with the second-form reset, all of
  its own module and chip).
- `BUILD` and `BUILD_windows`: `--check-hw-claims` gets `--repo-root ../../../.. --package-dir .`, so the reader
  has one explicit trust root and finds the receipts.
- `tests/evidence.rs`: tests for each of the above.

## 0.6.0

Release-gate evidence (#20808, VER18 8.8 and 14.6): the receipts as assurance claim rows.

- `src/evidence.rs`: reads both committed receipts (`parse_receipt`, a strict reader of the row grammar of
  VER18 8.2), computes each row's method (`enumerated`, `sat-drat`, `induction(k)`), rung (`exhaustive` for a
  full enumeration, `tested` for a restricted one, `checked` for a SAT or induction row, citations resolved to
  the weakest cited row, never above `checked`) and assumptions (VER18 9.3, from the row's kind), and renders
  `evidence/hw-claims.json` deterministically. The label of a SAT row is `checked`; the certificate is the
  digest of the obligation's CNF (solver-independent).
- `src/cli.rs`: `gen-evidence` and `check-evidence` (`--manifest <path>`, default `evidence/hw-claims.json`);
  `check-evidence` regenerates from the committed receipts and compares byte for byte, exit 0 current, 1 stale
  or untranslatable, 2 file trouble. `run_evidence` is the testable entry. No proof is re-run.
- `evidence/hw-claims.json`: 48 rows (8 enumerations: 7 `exhaustive`, 1 `tested`; 40 `checked`: 30 `sat-drat`,
  10 `induction(1)`), recording the SHA-256 of each receipt.
- `BUILD` and `BUILD_windows`: `check-evidence`, then `ca-assurance-report --check-hw-claims`.
- `tests/evidence.rs` (17 tests): byte-for-byte staleness, tamper and hostile-input refusals, rung and method
  mapping, citations, assumption groups, the command line.
- New dependency: `coding_adventures_sha256` (in-repository path crate) for the receipt digests.
- `receipts/blocks.txt` and `receipts/cpu.txt` are byte for byte unchanged.

## 0.5.0

Slice 3 client (#20806, VER18 5.6, 12.4): the whole-CPU step refinement.

- `src/cpu_spec.rs`: the layout of the flat top netlist found **by symbol name** (`TopLayout`), the
  `abs` wiring table with the kit-to-oracle stack rotation, the `Boundary` (`phase = 0`) and
  `Inv` (stack pointer not 3) predicates, `Ingot4Machine` (the `ingot4-isa` step as an `hw_proof::Machine`:
  `ext = [b1, b2, test]`, `done_1 = halted OR one-byte`, observation `rom_addr` PC then PC + 1, `cy`, `halted`,
  `phase` 0 then 1), and test-only variants (`LengthRule`, `InitRule`, `with_defect`). `Init_A` is derived from the
  ISA model's `State::reset`.
- `src/cpu_dbg.rs`: the debug pin. `dbg_cut` (the CPU netlist with every flop turned into an input bit of a new
  port `q`, only `dbg` kept), `DbgSpec` (`dbg = halted ? R[rom_data[3:0]] : ACC`) and the `comb-equiv` claim.
- `src/cpu.rs`: per width 8 and 12, `gate/ingot4/cpu-w{w}/inv/stack-ptr/{base,step}`, `/reset` (second form),
  `/refine` (K = 2), `/reset-all` (first form: every flop cleared, `IR` included) and `/dbg/miter`, emitted together,
  under `cpu::limits()` (4 observed ports).
- `src/cli.rs`: `gen-cpu` and `check-cpu` (default `receipts/cpu.txt`); `gen` and `check` are unchanged and
  `receipts/blocks.txt` is byte for byte the same. The printed rung of a row that cites others is now the one of
  `rungs` over the whole receipt (it printed `tested` for the refine rows, from `rung_of`).
- Security: the success lines of `gen`, `check`, `gen-cpu` and `check-cpu` (`wrote ...`, `... is current`) now escape
  the receipt path with `show`, as the error lines already did, so a newline or an escape sequence in `--receipt`
  cannot forge a report line or drive the terminal (test `a_receipt_path_with_control_characters_is_escaped_in_the_report`).
- Input classification (hw-proof's security fix for refine claims): the refinement declares `.reset_input("rst")` and
  `.control_input("test")` next to `.data_input("rom_data")`, with no `Env`. The refine rows' `iface` gains
  `reset=rst`, so every spec digest changed. The verdicts and CNF hashes are the same. The tests call the
  three-list `supports_isa_equivalence(memory, data, reset)` and check that another data input, a reset list of
  `rst` and `test`, or `test` alone is refused.
- Windows: `a_receipt_path_with_control_characters_is_escaped_in_the_report` cannot create a file named with a newline or an escape there (Windows forbids characters 1–31 in names). On Windows the test checks the refusal instead: a non-zero exit, and the path escaped in the error line.
- `receipts/cpu.txt`: 12 rows, all `checked`. Refine: 5,173 AND nodes (W = 8) and 5,837 (W = 12), UNSAT with
  DRAT accepted, 4,198 and 4,218 conflicts, about 1 s each, 13 MB. No case split. `gen-cpu` takes about 3.4 s on
  this machine (2.3 s was measured before `reset-all` and `dbg`, on a machine of unknown relative speed; `reset-all` is
  about 0.4 s a width).
- Review follow-ups: the claim that the second-form reset zeroes `IR` was false (flipping an `IR` flop's reset
  value leaves the second form, the invariant and the refinement UNSAT); the text now says `IR` is a
  don't-care in substance, justified by the refine row, and the first-form `reset-all` claim covers `rst` clearing
  every flop. `dbg` was outside the claim and the scope was unstated: `phase` is now observed, `dbg` has its own
  claim, and VER18 12.4.2 states the scope. `Inv` is shown decorative (constant-true `Inv` also holds) and why
  that is harmless. `Cpus::at` removed.
- Tests: `tests/cpu_layout.rs` (layout, lock-step against `TopCpu` and `step_scalar`, length rule),
  `tests/cpu.rs` (rows, closure, wrong rotations, wrong length rules, all 29 ISA defects, gate-edit sample),
  `tests/cpu_hostile.rs` (tampered refine rows, wrong `mach=`/`init=`/`abs=`, missing invariant, CLI, a failing
  specification), `tests/cpu_reset_dbg.rs` (every flop's reset value, stale `IR`, `phase` pin tied, the `dbg` cut
  and claim and its mutants, constant-true `Inv`, `Init_A` against the scalar reset state, the printed rung) and
  `tests/cpu_sweep.rs` (every gate edit of the cone of `Bad` at W = 8: 2,594 edits, 2,536 caught, 58 equivalent; W = 12
  every sixth edit). The equivalents are checked independently of the claim's `Boundary` and `Inv`, from every
  program-reachable state shape, comparing all outputs and all flops (`dbg`, `phase`, `IR` included).
- BUILD and BUILD_windows run `check-cpu` and `cpu_layout` in debug; `required_capabilities.json` text names `receipts/cpu.txt`.
- Dependencies: `ingot4-isa`; dev: `cpu-lockstep`.
- No `effect_certificate.json` is committed: this crate has none today, and `--verify-cert` wants a generated
  `src/capabilities.rs` whose header carries a status word the words test forbids in sources.

## 0.4.0

Security review at push (INFO items taken): `stack_mod_native` no longer indexes past the three
slots on a push at `ptr = 3` (outside the invariant, never compared; it now writes no slot, as the
bit-vector form does), and `tests/words.rs` accepts a row with `inv` only at rung `tested` (read
alone). Receipt: only the `spec` source digests of the ten rows citing `stack_inv.rs` changed.

Review fixes (slice 2):

- `tests/reset_inv.rs`: the "reset removed" test was mislabelled (`FlopSibling` makes a DFF_S, which
  sets the flop). It is renamed `a_flop_that_is_set_instead_of_reset...`; a new test really removes
  the reset (hand-built `FlopKind::Dff`, `r = None`) at the first, a middle and the last flop of all
  eight blocks and asserts the counterexample is on that bit.
- `stack_inv::stack_mod_native` and `stack3_under_inv_claim`: an independently written native-integer
  form for the enumerated W = 3 under-Inv claim (VER18 7.5). Receipt: only the `spec` source-digest
  field changed, on every row citing `stack_spec.rs` or `stack_inv.rs` (their source text changed);
  no verdict, count or control changed.
- `check_bytes` calls `hw_proof::check` again; a non-UTF-8 receipt is refused (`HW09`) directly.
- The teeth test names `rst` as the receipt's claim does and asserts `rst = 0` in the counterexample.
- `stack_inv.rs` and the README state that under the invariant `StackModSpec` equals `StackSpec`, so
  the under-Inv rows are entailed by the all-states rows; the duplicate `gather` is shared.
- VER18 12.2: the slice-2 paragraph moved below the claim table, which is whole again.

Slice 2 claims (VER18 5.3, 5.5, 8.8, 12.2, 12.3): reset, the stack-pointer invariant, and the
stack stated under it.

- `src/reset_spec.rs`: `RstAt` (the `rst` predicate, by port index; a test checks the port is
  named `rst`) and `reset` claims, `<block>/reset` for `pc-w8`, `pc-w12`, `acc-cy`,
  `stack-w8`, `stack-w12`, `model/stack-d3-w3`, `regfile-16x4` and `model/regfile-4x1`: from any state, with
  `rst = 1`, one clock gives all-zero (PF46 section 5, PF46d section 7), no don't-care flop.
- `src/stack_inv.rs`: `PtrNotThree` (`NOT(ptr[1] AND ptr[0])`, VER18 12.3), the three invariant
  claims `inv/stack-ptr-w8`, `inv/stack-ptr-w12`, `model/inv/stack-ptr-w3` (1-induction, base and
  step rows), and `StackModSpec`, the pure mod-3 stack with nothing about `ptr = 3`, in three
  step claims `stack-w8-under-inv`, `stack-w12-under-inv`, `model/stack-d3-w3-under-inv` that cite
  the invariant and the reset claim. The all-states stack claims are kept. The netlist satisfies
  the invariant at every width.
- The necessity control (VER18 7.2) is a test, because the engine has no `M-relax`: the same pure
  specification without `with_inv` is SAT with `ptr = 3`.
- `regfile-16x4/reset` (64 flops, all zero) is the eighth reset claim, added once the engine's control
  search reserved slots for flop and reset-network edits (it had refused the claim with `HW06`).
- Receipt: 25 claims, 36 rows; `gen` and `check` about 0.8 s and 12 MB in release.
- `compare_receipt` (new) is the comparison half of `check_bytes`; `tests/hostile.rs` generates the
  receipt once (`OnceLock`) and compares every tampered copy against it, with full sampling in both
  profiles (a flipped byte at every 100th position, a forged digest in every row), instead of
  regenerating per case. `check_bytes` stays covered end to end.
- Tests: `tests/reset_inv.rs` (12). Existing count assertions updated (`engine.rs`, `hostile.rs`);
  `words.rs` accepts a row stated under an invariant as `tested` when read alone.
- VER18 12.2/12.3 updated: per-width ids for the invariant and the under-invariant stack claim.

## 0.3.0

Slice #20804 (step-equivalence part): the return stack and the register file.

- `gate/ingot4/stack-w8`, `gate/ingot4/stack-w12` (`return_stack_module`, 3 deep) and
  `gate/ingot4/regfile-16x4` (`regfile_module`, `REGFILE_CFG`), specifications in
  `src/stack_spec.rs` and `src/regs_spec.rs` written from PF46 sections 5 and 6 and PF46d section 4,
  with the async reset as an ordinary input. No `inv` or `reset` claim is cited. PF46 section 6.4 and PF46d
  section 7 give push-beats-pop, port-1-wins and reset clearing the stack entries, but section 6.4
  is "as built" (written from the crate), so those are not an independent source; the spec headers
  say so. Only the pointer value 3 is in no PF46 text: its as-built behaviour is now recorded in
  PF46 section 6.4 (which also had an erratum fixed: the two register-file write ports are for
  `FIM`, `XCH` uses port 0).
- All three are above `enum_bits` 24 (37, 47 and 87 input bits), so each is a single-form claim with
  a `/miter` row (`checked`, `collapsed no`) and no `/exhaustive` row. Scaled siblings of the same
  generators, `gate/ingot4/model/stack-d3-w3` (17 bits) and `gate/ingot4/model/regfile-4x1` (15 bits),
  have a separately written native form and an `/exhaustive` row (`domain: full`, 131072 and
  32768 cases) that cross-checks the generic specification code.
- Flop order is by name bytes: stack `e0_q_* e1_q_* e2_q_* sp_*`, register file `R0 R10 .. R15 R1 ..
  R9`; `StackLayout` and `RegsLayout` encode it and `tests/mem.rs` checks it against the netlist
  symbols and with a two-flops-swapped netlist.
- Tests: `tests/mem.rs` (22): full sabotage sweeps (stack 246 / 318 / 156, register file 1052 / 109;
  one equivalent mutant per stack, listed and explained: stuck-at-1 of `NOT sp0` in `at_last`),
  wrong specifications, port completeness, literal PF46 vectors. `StackSpec::new` and `RegsSpec::new`
  refuse out-of-range shapes.
- Receipt: 11 claims, 18 rows; `check` takes about 0.3 s and 13 MB in release (3.4 s in debug).
- `tests/hostile.rs`: the report-length assertion is 29 lines; in debug builds the tamper loops
  sample half as densely (every regeneration costs 3.4 s there); `BUILD` runs it in debug again.

## 0.2.0

Slice #20802: `step-equiv` claims for the sequential blocks.

- `gate/ingot4/pc-w8`, `gate/ingot4/pc-w12` (program counter at both profile widths) and
  `gate/ingot4/acc-cy` (accumulator + carry), specifications in `src/pc_spec.rs` and
  `src/acc_spec.rs` written from PF46 sections 4.2, 5, 6.4 and PF46d 4.2, 4.3, 7, with the async
  reset as an ordinary input. No `inv` or `reset` claim is cited.
- The receipt's `enum-bits` is 24: the W = 8 counter (19 bits) and the accumulator (13 bits) get
  `/exhaustive` rows (`domain: full`); the W = 12 counter (27 bits) is a single-form claim with
  a `/miter` row only.
- Specifications are shaped differently from the netlists so no miter folds (`collapsed no`).
- Flop order is by name bytes (`0 1 10 11 2 ...` from W = 11); the counter specification applies
  it and a test checks it against the netlist symbols.
- Tests: `tests/seq.rs` (17 and one opt-in), full sabotage sweeps (99, 151 and 20 mutants, all
  caught), wrong specifications, port completeness.
- Review fixes: `tests/hostile.rs` runs in the debug (overflow-checked) BUILD line again; literal
  PF46 vectors for the counter and the accumulator (native form and netlist), and the test
  models' header no longer reads as independent of the specifications; an `#[ignore]`d two-form
  W = 11 counter claim compares the permuted native form with the symbolic form (about 12 s,
  `cargo test --release --test seq -- --ignored`); the unsupported "twenty times the budget" is
  replaced by the measurements; `PcSpec`/`pc_native` refuse a width outside 1..=16; stale 0.1.0
  text (crate description, headers, BUILD comment, VER18 14.3) brought up to date.

## 0.1.0

Security review at push: the `wrote <path>` and `<path> is current` success lines escape the
receipt path through the same `show()` as every error line (a newline, ESC or bidi override in
`--receipt` reached stdout raw); a test pins it and fails without the fix. The capability file now
says that only `..` is refused and absolute paths are the caller's choice.

Review round 1: the sabotage sweep is the whole catalogue (514/372/24, all caught, asserted
equal to the total); each block's module is the netlist top (`module ingot4_alu`, no wrapper);
`tests/pf46_semantics.rs` re-derives every decoder line from instruction semantics; the
decoder specification now cites its real sources; the command line takes `args_os` and maps a
failed write to standard output to exit 2; the receipt reader re-checks the opened handle and
names the path in errors; temporary names are tried in turn instead of failing on a stale one;
tests use fresh scratch directories only and the word scan covers BUILD_windows, the
capability file and the tests.

First chip client of the hardware-proof engine (VER18; #20800, #20801; epic #20816).

- Specifications written from PF46 (the decoder's control-line names and `alu_op` assignments
  from PF46d section 4 and the header of `ingot4-netlist/src/decoder.rs`) and independent of the
  builders' gate networks: the ALU (every op,
  carry and borrow), the instruction decoder (all 256 opcodes in both phases, every control
  line) and the JCN condition, each in two forms (`BvDomain` for the SAT miter and the 64-lane
  enumeration, and a plain-integer native form), so the receipt can say `domain: full`.
- Claims `gate/ingot4/alu`, `gate/ingot4/decoder`, `gate/ingot4/jcn-condition`; `gen` writes
  `receipts/blocks.txt`, `check` regenerates it and compares byte for byte (wired into BUILD).
- The receipt has, per block, a `/miter` row (UNSAT, DRAT accepted, rung `checked`, sabotage
  control SAT and replayed, per-output controls all killed) and an `/exhaustive` row
  (`domain: full`, 8192, 512 and 128 cases).
- Tests: committed receipt current, tampered and hostile receipts (`HW09`), every one-gate
  sabotage of each block caught with an independently replayed counterexample, wrong
  specifications caught by SAT and enumeration alike, the ALU native form against
  `intel4004-gatelevel`, forbidden-word scans.
- Found while writing the ALU specification: the incoming borrow of SUB is `CY` itself (the
  carry-in is `~CY`); a first reading as `~CY` was refused by the engine with a counterexample
  at once, as it should be.
