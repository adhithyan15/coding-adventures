# ING05 - Ingot brick kit v1: reusable, validated hardware bricks

**Status:** Draft for owner review. Specification only: no implementation code
comes with this document.
**Depends on (read first):** [ING00](ING00-ingot-cpu-family.md) (the chip
contract, gates G1-G7 and G-sec, section 9.3 "the kit never depends on a chip"),
[ING01](ING01-ingot-scaling-roadmap.md) (section 4 defines what a brick is and
sections 3 and 5 name the first consumers), [VER18](VER18-hardware-proofs.md)
(receipts, rungs, citation closure), [VER04w](VER04w-warrant-bits.md) (Warrant
`Bits<N>`, the language for brick contracts), [PF46](PF46-ingot-4-cpu.md) and
[PF46d](PF46d-ingot-4-top-level.md) (Ingot-4, the worked example).
**Sibling documents (written concurrently, not edited here):** ING04 (the
Ingot-4004 chip) and GPU00 (the Ingot-G1 GPU). This document gives them bricks;
they own the chip-level wiring and ISA text.
**Tracking:** GitHub issues (epic #20816). This file says *what* and *why* and
carries no status table; each slice of section 7 becomes an issue when started.
**Vocabulary rule:** rungs are `tested`, `bounded(N)`, `exhaustive`, `checked`
(VER18 section 2.4). The word `proved` is never used for our evidence.

---

## 0. The one-paragraph version

ING01 section 4 says a chip should be "a short list of bricks, a decode table
and a golden corpus". Today that is only half true. Ingot-4 has good blocks
(ALU, decoder, PC, stack, register file) with good proofs, but the proofs are
filed under the *chip* (`gate/ingot4/...`), so no second chip can cite them;
the small generators in `hnl-builder::datapath` have no claims of their own;
there is no receipt that names a brick and its parameters; and nothing checks
that a chip's instance of a block is the netlist that was proved. This document
closes those gaps in three moves. First, it defines **"well validated"** as a
list of mechanical checks (section 2), centred on a *brick claim*: a receipt
keyed by `(name, version, params, netlist hash)` that a chip cites through a
committed lock file and a `check` binary re-verifies. Second, it decides the
**crate layout** (section 3): family crates above `hnl-builder`, a separate
model crate, one proofs program, and a hash-identical migration that leaves
every existing Ingot-4 receipt byte-for-byte unchanged. Third, it lists the
**v1 catalogue** (section 4) and a **slice plan** (section 7), ordered so that
the bricks shared by Ingot-4004's memory chips, the two microcontrollers
(Ingot-4M and Ingot-8M), Ingot-8 and the GPU come first.

```
  chip crates (data + wiring)          ingot4-netlist  ingot4004-netlist  ingot8-netlist  ingot-g1 ...
        |  cite by lock file                    \            |                /
        v                                        v           v               v
  brick family crates (builders)       hnl-bricks-arith  -mem  -io  -bus        (kit, no chip names)
        |                                        ^
        v                                        | independent, never imports builders
  hnl-builder (netlist DSL)  <--  brick-models (reference models over BvDomain)
        |                                        |
        v                                        v
  gate-netlist-format                      hw-proof (engine)  --> brick-proofs (program: gen / check)
```

---

## 1. What exists today (audit)

All paths are relative to `code/`. Facts below were read from the tree at the
commit this branch is based on, not from earlier specs.

### 1.1 The kit, crate by crate

| Crate | What it is | What a brick needs from it |
|---|---|---|
| `packages/rust/gate-netlist-format` | Netlist types, cells, hierarchy, `flatten` | The data a builder emits |
| `packages/rust/hnl-builder` | `NetlistBuilder` (`builder.rs`) and `datapath/` (`arith.rs` 404 lines, `select.rs` 196, `seq.rs` 559). Depends only on `gate-netlist-format` | The home of the builders. No proof dependency (correct direction) |
| `packages/rust/hardware-vm` | HNL simulator (`eval.rs`, `hnl.rs`) | The concrete simulator for lock-step and replay |
| `packages/rust/hnl-flat`, `hnl-aig` | Flat form with per-module SHA (`hnlf-sha256`), AIG with flop cut | `module-sha`: the hash that already binds a claim to a netlist |
| `packages/rust/hw-proof` | The engine: `Claim` (`comb`, `step`, `reset`, `invariant`, `bmc`, `refine`), `BvDomain`, `enumerate`, `miter` + `cdcl-sat` + `drat-check`, `mutate` catalogue, `receipt` (`gen`, `check`, `closure`, `cites`) | Everything except the *brick* notion: ids are `gate/<chip>/...`, citation is within one job list |
| `packages/rust/hnl-verilog` | HNL to Verilog writer, golden files for Ingot-4 tops | Verilog emission |
| `programs/rust/hnl-verilog-votes` | `gen`/`record` (local, needs Yosys, Icarus, Verilator) and `check` (CI, no tools); 22-design corpus, `results/*.json` | The external votes |
| `packages/rust/cpu-lockstep` | `Oracle` trait, runner, mutation, adapters for `intel4004-simulator` and `intel4004-gatelevel` | Oracle adapters (CPU-level, not brick-level) |
| `packages/rust/ingot4-isa`, `ingot4-oracles`, `programs/rust/ingot4-golden` | Warrant-shaped ISA machine, netlist oracle and single-cell mutants, golden corpus | Chip-level, reused by chips, not bricks |
| `programs/rust/ingot4-proofs` | The chip proofs program: `*_spec.rs` per block, `blocks.rs`, `receipts/blocks.txt` and `cpu.txt`, `evidence/hw-claims.json`, `gen`/`check`/`gen-evidence`/`check-evidence` | The pattern every brick proof follows |
| `packages/rust/ca-assurance-report` | Reads receipts independently (`hardware_receipts.rs`), computes rungs, weakness matrix | The consumer of brick rows |
| `assumptions/` | VER13 catalogue, `evidence-kinds.json`, proposed Ingot ids (`ingot4-ids.proposed.json`) | Id and assumption vocabulary |
| `packages/rust/block-ram`, `cpu-cache`, `cpu-pipeline`, `branch-predictor`, `gpu-core`, `intel8051-simulator` ... | Behavioural simulators | Candidate reference oracles, never bricks |

### 1.2 Every existing block against the seven parts of ING01 section 4.1

Legend: **Y** present; **p** partial (explained); **-** absent. The seven
parts are: **B** builder in inline/module/instance forms; **M** independent
reference model over `BvDomain`; **C** contract (prose, and Warrant); **P** proof
template (`prove(params) -> Receipt`); **S** sabotage set with replay; **K**
brick claim (receipt keyed by name, version, params, netlist hash, citable by
another chip); **G** gates (own README, CHANGELOG, G1-G3, G-sec rows).

`hnl-builder::datapath` (`packages/rust/hnl-builder/src/datapath/`):

| Block | B | M | C | P | S | K | G | Notes |
|---|---|---|---|---|---|---|---|---|
| `half_adder`, `full_adder` | Y | - | p | - | p | - | p | Covered only through the ALU and adders that use them |
| `ripple_adder` | Y | - | p | - | p | - | p | `tests/test_arith.rs` simulates against Rust integers (`hardware-vm`), which is `tested`, not a claim; used inside `ingot4_alu` |
| `incrementer`, `decrementer`, `subtractor` | Y | - | p | - | p | - | p | Inside PC and ALU; no own claim |
| `equal`, `is_zero`, `equals_const` | Y | - | p | - | p | - | p | `is_zero` feeds `jcn_taken`; no own claim |
| `mux_tree`, `decoder_n`, `decoder` | Y | - | p | - | p | - | p | `tests/test_select.rs` simulation only |
| `register` | Y | - | p | - | p | - | p | Inside `acc_cy`, `pc` |
| `up_counter` | Y | - | p | - | p | - | p | Inside `pc` |
| `regfile` (`RegFileCfg`) | Y | Y | p | Y | Y | p | p | Proved by `ingot4-proofs` as `regfile_16x4_r1w2` and the enumerable twin `regfile_4x1_r1w2`; model is `regs_spec.rs`; ids `gate/ingot4/regfile-16x4/*`, so **chip-scoped, not citable** |
| `stack` (`StackCfg`) | Y | Y | p | Y | Y | p | p | Proved at w8, w12, and the twin `stack_d3_w3` with the invariant "stack pointer is never 3"; model `stack_spec.rs`; chip-scoped |

`ingot4-netlist` (`packages/rust/ingot4-netlist/src/`):

| Block | B | M | C | P | S | K | G | Notes |
|---|---|---|---|---|---|---|---|---|
| `alu` (4-bit, `alu_op`) | Y | Y | p | Y | Y | p | Y | Exhaustive (4096 patterns x ops) plus miter; `alu_spec.rs`; `test_sabotage.rs` sweeps **every** cell mutation. Chip-scoped, op codes are Ingot-4's |
| `acc_cy` | Y | Y | p | Y | Y | p | Y | `acc_spec.rs` |
| `decoder` (`decode`, `jcn_taken`) | Y | Y | p | Y | Y | p | Y | Chip-specific table; belongs to the chip, will become `decode-pla` output |
| `pc` (`pc_w8`, `pc_w12`) | Y | Y | p | Y | Y | p | Y | Proved at w8 and w12 (SAT) plus reset; a generic counter-with-load worth promoting |
| `regs`, `stack` | Y | - | - | - | - | - | p | Thin wrappers over the `datapath` generators (`regfile_module`, `return_stack`), proofs go through the generator |
| `top` (`build_top`) | Y | Y | Y | Y | Y | - | Y | Whole-chip: `cpu.txt` refines the `ingot4-isa` machine; not a brick |

Verification crates:

| Crate | B | M | C | P | S | K | G | Notes |
|---|---|---|---|---|---|---|---|---|
| `hw-proof` | n/a | n/a | n/a | engine | `mutate` | receipts | Y | Has the fail-closed receipt discipline; lacks the brick key |
| `hnl-verilog` | Y | - | - | - | - | - | Y | Golden files for two chip tops only; no per-brick Verilog |
| `hnl-verilog-votes` | n/a | gold model from `hnl-aig` | - | - | mutants | `results/*.json` | Y | 22 designs; no brick designs |
| `cpu-lockstep` | n/a | adapters | - | - | `mutation.rs` | - | Y | 4004 only |

**What the audit says.** Of the seven parts, **B** and **G** are in good shape;
**M**, **P** and **S** exist for the five blocks Ingot-4 happened to need and
are written well (independent specs, exhaustive twins, SAT, controls); **C** is
prose only (no Warrant for any block; `ingot4-isa` is the only Warrant-shaped
artefact); and **K** does not exist. The three structural gaps are:

1. **No brick key.** Receipt ids are `gate/ingot4/...`. Nothing records "this is
   `regfile` v1 at 16x4 r1w2" in a form another chip can name.
2. **No citation across receipts.** VER18 section 8.8 closes citations within
   *one* run's job list. A second chip cannot cite Ingot-4's `regfile` row.
3. **The cheap bricks are unclaimed.** Adders, incrementers, comparators, muxes,
   decoders, registers and counters are only validated by being inside bigger
   blocks. They are the bricks most often reused.

There is also a layout fact to design around: `ingot4-netlist` already depends on
`hnl-builder`, so the dependency direction (chip on kit) is right today; what is
missing is a place for **proofs** of kit bricks that is not a chip's program.

---

## 2. What "well validated" means for a brick

A brick is **well validated** when a machine can answer "yes" to every row of
the checklist in 2.9 without a human reading anything. The rest of this section
defines each part. The teaching version: a brick is like a gauge block in a
machine shop. It is trusted because it was calibrated against a standard
(independent model), the calibration is written down with the block's serial
number (the claim key), anyone can recalibrate it (`check`), and the
calibration certificate becomes void the moment the block is ground down
(netlist hash change).

### 2.1 The brick claim and its key

A **brick claim** is the set of receipt rows (VER18 section 8.2) that a brick's
proof template produces for one parameter set, plus a small manifest line. Its
key is

```
BrickKey = ( name, version, params, module-sha )
```

* `name`: lowercase kebab-case, unique in the kit (`ripple-adder`, `ram-flops`).
* `version`: an integer `vN` owned by the builder crate. It changes only when
  the brick's *intended behaviour or interface* changes (a new port, a changed
  contract). A pure refactor that leaves the netlist identical changes nothing.
* `params`: a canonical string, keys sorted, no spaces, for example
  `w=4;cin=1` or `depth=16;width=8;rd=old`. Every builder parameter appears. A
  parameter that is a data blob (a ROM image, a decode table) appears as
  `image=sha256:<hex>`, so the blob is part of the key.
* `module-sha`: the `hnlf-sha256` that `hnl-flat::from_netlist` produces for the
  brick's **module-as-top** (the module and every submodule it instantiates),
  exactly the `module-sha` field VER18 already writes. This is what binds the
  claim to bytes: the claim is about *this* netlist.

Receipt ids for a brick row use a distinct family so that brick rows can never
be confused with a chip's:

```
gate/brick/<name>/<params-slug>/<obligation>          e.g. gate/brick/ripple-adder/w4/exhaustive
                                                           gate/brick/regfile/d16w4r1w2/miter
                                                           gate/brick/timer/c8p4/inv/base
```

`<params-slug>` is a short stable abbreviation derived from `params`; the full
`params` string is carried in the row's brick trailer (2.2). **This id family is
a proposal**: it must be checked against the ING00 section 6.1 id grammar and
against whether `hw-proof` requires the `gate/<chip>/` prefix. Slice K1 (section
7) begins with exactly that check, and if `hw-proof` demands a chip token the
minimal amendment is that the "chip" of a brick receipt is the family program
(`bricks-arith`) while the id keeps its `gate/brick/` shape.

### 2.2 The receipt format (extension of VER18 section 8.2)

Brick receipts are ordinary `hw-proof 1` receipts, one file per family under the
proofs program (`receipts/arith.txt`, `receipts/mem.txt`, `receipts/io.txt`,
`receipts/bus.txt`), generated by `gen` and re-run by `check` byte for byte.
Everything VER18 already puts in a row (netlist, module, module-sha, method,
domain, cases, cnf, spec sha, control, witness, label, and so on) is unchanged.
Two additions, both in the **optional trailer** VER18 already uses for `kind`
and `cites`, so existing rows stay byte-identical:

| Trailer field | Meaning |
|---|---|
| `brick <name> v<N> params <canonical>` | The key minus the hash (the hash is the row's own `module-sha`). Present on every row of a brick claim |
| `contract sha256:<hex>` | Digest of the brick's contract text (2.8). Editing the contract regenerates the row. `-` until the Warrant slice (K6) lands |

and one new row **kind** for the *citing* side:

| Row kind | Meaning |
|---|---|
| `brick-cite` | A chip receipt row that says "module `<M>` in this chip's netlist is brick claim `<key>`". Carries `cites` pointing at the brick row ids, and `module-sha` of the *chip's* instance |

Nothing in the receipt says `proved`; labels stay `checked`, `exhaustive`,
`bounded(N)` (VER18 section 8.6).

### 2.3 How a chip cites a brick, and how `check` re-verifies it

The chip never copies brick evidence. It commits a **lock file** next to its
receipts, `bricks.lock`, one line per brick instance it uses:

```
brick regfile v1 params d16w4r1w2 module regfile_16x4_r1w2 module-sha hnlf-sha256:2048... receipt arith.txt@sha256:9c1e...
brick ripple-adder v1 params w=4;cin=1 module ripple_adder_w4 module-sha hnlf-sha256:aa31... receipt arith.txt@sha256:9c1e...
```

`check` for the chip (the existing `ingot4-proofs check`, extended) does, in
order, and fails closed on any step:

1. **Rebuild.** Build the chip's netlist. For each lock line, locate the module
   by name, convert it module-as-top (`module_as_top` as `blocks.rs` already
   does), and compare its `hnlf-sha256` with the lock's `module-sha`. A
   mismatch means the chip's instance is not the proved netlist; this is the
   VER18 section 10.2 condition 7 and 10 check, reused unchanged.
2. **Find the claim.** Open the pinned brick receipt (size-capped, regular file,
   as `cli.rs` already does), require its SHA-256 to equal the lock's pin, and
   require every row with that brick key to exist, to carry the same
   `module-sha`, and to be of a rung the chip is willing to cite (the chip's
   manifest states a minimum rung per use).
3. **Emit the citing rows.** The chip's receipt gets one `brick-cite` row per
   lock line (ids stay chip-scoped, for example `gate/ingot4/regfile-16x4/cites`).
   The assurance report's independent parser (`hardware_receipts.rs`) must accept
   the new kind and recompute that the cited rows exist.
4. **Report the weakest link.** A citing row ranks no higher than its weakest
   cited row (VER18 section 8.8, already the rule for `cites`).

Two verification depths, by name:

* `check` (the default, fast): steps 1 to 4. It trusts that the brick receipt is
  current *because its own CI job ran the brick `check`*, which is why the lock
  pins the brick receipt's SHA-256. It re-runs no SAT.
* `check --deep` (release gate F10, and any time the lock changes): in addition,
  runs the brick family `check` in memory (regenerate and compare, re-running the
  miters, DRAT checks, enumerations and controls) for exactly the cited keys.

The brick receipts themselves are verified by their own program: `brick-proofs
check` regenerates every brick claim from the *builders* and compares text, so a
builder edit that changes a netlist breaks that job, not a chip's.

### 2.4 What invalidates a claim

| Change | Effect | Why |
|---|---|---|
| Any change to the module-as-top netlist bytes (cell added, net renamed, order changed) | **Claim void.** Lock `module-sha` mismatch (step 1) | The claim is about bytes. Renames count: the hash does not reason about equivalence |
| Any parameter change | **Different key; no claim.** Needs its own claim, or a chip re-proof | ING01 section 4.3: a claim at width W is not a claim at 2W |
| `version` bump | Old claim no longer matches the lock; chips must re-pin | A behaviour change is a different brick |
| Reference model source changes | Row's `spec` sha changes, so the receipt regenerates; chips re-pin the new receipt digest | The model *is* part of the evidence |
| Contract text changes (`contract` sha) | Same | Contract and netlist must travel together (G7) |
| `hw-proof`, `cdcl-sat`, `drat-check` change in a way that alters any row | `brick-proofs check` fails until regenerated | Receipts are reproducible; the TCB ids are in the assumptions list |
| Sabotage set changes (a mutant added or dropped) | Control index in the row changes; regenerate | A weaker sabotage set must be visible in a diff |

A claim is **never** weakened silently: because every case above changes a
committed text file, the damage shows as a diff in a receipt, a lock or a pin.

### 2.5 The independent reference model

Every brick ships a model written **separately** from the builder, never
wrapping it (ING00 G4: "independent means written separately, not a wrapper of
the thing under test"). Concretely, three layers, strongest last:

1. **Native model** (`NativeIo -> NativeOut`, plain Rust integers): used for the
   exhaustive enumeration row (`with_native`, as `alu_native` does).
2. **`BvDomain` model** (`Spec::eval` over `D: BvDomain`): the same behaviour
   written once so it runs concretely (replay) and symbolically (SAT miter),
   "written in the other style" (VER18 section 7.5) so a copied bug is not
   shared between the native and the symbolic form.
3. **Independent oracle** where one exists: a historical simulator
   (`intel4004-simulator` RAM and ROM-port behaviour for the MCS-4 bricks;
   `intel8008-simulator` for Ingot-8's port instructions; `cpu-cache` for the
   cache bricks later) or a separately written behavioural Rust model (a UART
   frame generator, a VGA timing generator). The oracle is compared in
   lock-step at the brick's simulator level (`tested`) and its cases are
   fed to the brick as directed vectors.

Independence is **mechanically enforced**, not promised:

* `brick-models` (the model crate) must not depend on any `hnl-bricks-*` crate or
  on `hnl-builder`, and the builder crates must not depend on `brick-models`.
  A test in `brick-proofs` parses the Cargo manifests of those crates and fails on
  an edge in either direction.
* A model file must not call any builder function (a source scan in the same
  test, as ING00 rule 9.3 is machine-checkable).
* The row's `spec` field is the SHA-256 of the model source, so a model edit is
  visible.

### 2.6 The sabotage set and mutation coverage

Evidence that only passes is worthless; each brick proves its proof can fail.
Three kinds of sabotage, all required:

1. **Engine control (existing, mandatory).** Every claim carries a `hw-proof`
   control from the `mutate` catalogue (`Dual`, `Invert`, `Stuck`, `SwapInputs`,
   `DropReset`) that must come back SAT and replay on the simulator
   (VER18 section 7.2). No control, no row.
2. **Sweep (new, generalising `ingot4-netlist/tests/test_sabotage.rs`).** For
   every brick whose claim has an exhaustive row, run **every** single-cell
   mutation of the module through the same check and require **zero survivors**.
   A survivor is allowed only if the sweep harness *proves it equivalent* (a
   miter between mutant and original is UNSAT, with DRAT) and records it as
   `equivalent` in the sweep report; an unexplained survivor fails the brick.
   **Mutation score = killed / (total - proven equivalent) = 100%.** For a
   brick whose real instance is too large to sweep (wide instance, SAT only), the
   sweep runs on the **enumerable twin** (the same generator at small
   parameters, as `stack_d3_w3` and `regfile_4x1` do) and the wide instance gets
   the first `k` catalogue mutations in deterministic order plus the named
   sabotage below; the row's label says so (the twin sweep is a separate claim
   id, `.../twin/...`).
3. **Named sabotage (per brick, written by hand).** Plausible *design* bugs,
   each a builder-level change rather than a random cell edit: a carry dropped at
   bit k, a write-enable ignored, a reset missing on one flop, an off-by-one in
   a counter terminal value, two chip-selects both active, a baud divider one
   too long. They are listed in the brick's contract file (2.8) and in section
   4 below; each must be rejected with a replayable counterexample.
4. **Model sabotage (new).** A deliberately wrong *reference model* (one
   operator swapped) must be rejected against the unmutated netlist. This shows
   the model is not vacuous: a model that agrees with everything proves
   nothing.

### 2.7 Exhaustive limits versus SAT

| Input + state bits of the module (the "enum-bits") | Method | Rung |
|---|---|---|
| At most 24 (the budget `blocks.txt` records as `enum-bits 24`) | Exhaustive enumeration, `domain: full`, **and** the SAT miter, which must agree (VER18 section 7.4 calibration) | `exhaustive` plus `checked` |
| Above 24, combinational, up to 64 bits wide | SAT miter against the `BvDomain` model with DRAT checked by `drat-check` | `checked` |
| Above 24, sequential | `step` claim under a reset claim and, where needed, an inductive invariant (`invariant` base and step); K-clock `refine` only for whole machines | `checked` |
| Sliced bricks (wide adders, ALUs) | **Slice composition** (ING01 section 4.3): exhaust the slice, prove by SAT that N slices plus lookahead equal the N-bit model | `checked`, both receipts recorded |
| Multipliers and dividers beyond 8x8 | SAT is weak here; exhaust up to 8x8, then partial-product structure plus SAT per adder row, else `bounded(N)` and say so | `exhaustive` / `bounded(N)` |
| Time-dependent bricks (timer, UART, VGA) | Per-clock `step` and invariants prove the next-state function; whole-frame behaviour by `bmc(N)` with `N` stated in the label | `checked` and `bounded(N)` |
| Memories | One cell or one line exhaustively; the array by SAT at a small instance plus an invariant; parametric symmetry stays a **stated assumption** (ING01 4.3), not a claim | `checked` at the instances proved |

Every brick therefore ships **two instances**: the **real** one (what chips
use) and an **enumerable twin** (same generator, tiny parameters). The twin is
not a substitute for the real claim; it is the evidence that the generator, not
just one lucky instance, is correct, and the carrier of the full sweep.

### 2.8 The contract and Warrant `Bits<N>`

Each brick has `contracts/<name>.md` (prose) and, when VER04w slice 4 has landed
(the evaluator, PR #21537 at the time of writing), `contracts/<name>.warrant`
under `profile hardware`. The contract states: **assumes** (input conditions the
brick relies on), **guarantees** (what it promises when assumptions hold),
**defined but unused** combinations (as Ingot-4's reserved ALU codes are),
**timing in clocks**, **reset state**, and the **named sabotage list**.

In Warrant, the guarantee of a combinational brick is a pure `model`, in the
VER04w style:

```
profile hardware
model Nibble = Bits<4>
model add_c(a: Nibble, b: Nibble, cin: Bool) -> Bits<5> =
    zext<5>(a) + zext<5>(b) + (if cin then bits<5>(1) else bits<5>(0))
```

The three-way agreement is then mechanical: the Warrant evaluator's value, the
Rust native model and the `BvDomain` model must agree on every input (for
`N <= 16` operands this is an exhaustive table check). Until slice 4 merges, the
contract is prose plus the Rust models and the receipt's `contract` field is `-`;
the brick is marked `contract: pending` in its README (ING00 section 9.4:
pending is recorded, never skipped). Two limits to state honestly: `Bits<N>` is
limited to `N <= 16` (`MAX_BITS_WIDTH`), so a wide brick's Warrant contract is
stated at its slice width and the wide statement is the SAT claim; and sequential
contracts need the `machine`/`refines` feature (ING00 section 5 items 2 and 3),
which is not built, so a sequential brick's Warrant contract is a combinational
*next-state function* until then.

### 2.9 Verilog emission and the external votes

Every brick instance in the catalogue is emitted through `hnl-verilog` and added
to the `hnl-verilog-votes` corpus (`src/corpus.rs`): Yosys (equivalence against
the gold model built from the `hnl-aig` cut), Icarus (event simulation against
`hnl_flat::Machine`) and Verilator (lint and time zero). The CI `check` of the
votes program regenerates and compares `results/<name>.json` without the tools.
These are **votes**, not proofs: they are listed in the brick's README as "voted:
yes (date, tool versions)" and are required for the `validated` tag below but do
**not** change the claim's rung. ROM-image bricks are special: the image becomes
a Verilog case table (or `initial` block), and the vote compares it with the
image, which is the cheapest independent check that the emitter did not drop an
entry.

### 2.10 The G-sec rows

Kit crates are pure (ING00 section 9.3b): `#![forbid(unsafe_code)]`, empty
`required_capabilities.json`, capability analyzer in `BUILD`,
`assurance-profile.json`, `ca-assurance-report --check`. Brick crates take only
*parameters*, never untrusted bytes, so the hostile-input rows (CWE-20, 502, 400,
770, 674, 407, 190, 704, panic-freedom) are applicable **at the builder
parameter boundary**:

| Row | What the brick crate must show |
|---|---|
| CWE-20 / 190 / 704 | Every parameter has a documented range; out-of-range (zero width, depth not a power of two where required, width over the limit, overlapping decode ranges) returns a typed `BuildError`, never a panic; boundary rows at `min-1`, `min`, `max`, `max+1` and at `usize::MAX` |
| CWE-400 / 770 | A hard cap on cells per brick (each builder states its cell count formula and a test checks the cap is hit by an attack parameter, as `hnl-builder/tests/hostile_resource.rs` does) |
| CWE-407 | The builder is linear or at worst quadratic in its parameters; a work-budget test with a worst-case parameter |
| CWE-674 | Builders iterate; hierarchy depth of instances a brick creates is stated and tested |
| panic-freedom | A fuzz corpus of parameter tuples through every builder asserts `Err`, never panic (VER05/VER06 where available) |
| CWE-502 | Applicable to the **lock file and receipts** (untrusted text), covered by `brick-kit` (2.11), not by the builders |
| Memory-safety and capability classes | Machine-excluded by the analyzer, as for `hnl-builder` |

### 2.11 The checklist (what `brick-conform` verifies)

A brick is tagged **validated** only if `brick-proofs conform` (slice K3) finds,
for every catalogue entry and every listed parameter set:

1. builder with inline, module and instance forms; parameter range doc and
   typed errors;
2. a model in `brick-models` and the independence test passing;
3. `contracts/<name>.md` (and `.warrant` once available, else `contract: pending`);
4. a `prove(params)` template registered in `brick-proofs`, producing rows with
   the `brick` trailer and a `spec` sha;
5. at least one engine control per claim; the sweep report with 0 unexplained
   survivors (or the twin sweep plus named sabotage for wide instances); named
   sabotage and model sabotage listed and rejected;
6. the real instance and an enumerable twin;
7. the brick in the committed receipt, `brick-proofs check` green;
8. the Verilog votes result committed and current;
9. README with quality-gates section (G1-G7, G-sec each *met* or *pending*),
   CHANGELOG, G1 coverage at 95%, G2 hostile-parameter tests, G3 integration
   (builder, flatten, simulate, AIG agree), assurance report with no open row;
10. every chip that uses the brick pins it in a `bricks.lock` (reverse check:
    `conform` lists consumers).

---

## 3. Crate layout

### 3.1 Recommendation

Keep `hnl-builder` as **the netlist DSL only** and split the bricks into
**family crates above it**, with the proofs and models outside them:

| Crate | Kind | Contents (v1) | Depends on |
|---|---|---|---|
| `hnl-builder` | existing | `NetlistBuilder`, plus `datapath::{select, register, up_counter}` kept as the tiny primitives for one release (see 3.3) | `gate-netlist-format` |
| `hnl-bricks-arith` | new | Moved from `datapath/arith.rs`: half/full adders, ripple, incrementer, decrementer, subtractor, equal, zero, constant compare. New: `alu-slice`, `flags-unit`, `rotate-unit`, `bcd-adjust`, `kbp`; later lookahead, barrel shifter, multiplier, divider | `hnl-builder` |
| `hnl-bricks-mem` | new | Moved from `datapath/seq.rs`: `regfile`, `stack`. New: `rom-cut`, `rom-image`, `sram-port`, `ram-flops`, `fifo` | `hnl-builder`, `hnl-bricks-arith` |
| `hnl-bricks-io` | new | `port-latch`, `input-sync`, `gpio`, `shift-register`, `timer`, `baud-gen`, `uart-tx`, `uart-rx`, `spi-master`, `watchdog`, `reset-sync`, `vga-timing`, `mask-unit` | `hnl-builder`, `hnl-bricks-arith`, `hnl-bricks-mem` |
| `hnl-bricks-bus` | new | `port-decoder`, `mmio-decoder`, `mcs4-rom-port`, `mcs4-ram-port`, `bus-mux8`, `seq-fsm`, `decode-pla`, later `irq-controller`, `bus-sync`, `bus-arbiter` | all of the above |
| `brick-kit` | new, pure library | `BrickKey`, params canonicalisation, lock-file parser and checker (no filesystem: bytes in, verdict out), `brick-cite` row logic, the independence rules as data | `hw-proof` (receipt types only) |
| `brick-models` | new, pure library | Independent reference models: `NativeIo` functions and `BvDomain` specs, plus behavioural oracles (UART frame generator, VGA timing generator) | `hw-proof` (for `BvDomain`), **no** `hnl-*` builder crate |
| `programs/rust/brick-proofs` | new program | One proofs program for all families: `gen`/`check <family>`, `check-lock`, `conform`, `sweep`; the only crate that touches files, with narrow capabilities | everything above |

Dependency direction, one line: **`gate-netlist-format` <- `hnl-builder` <-
`hnl-bricks-arith` <- `hnl-bricks-mem` <- `hnl-bricks-io` <- `hnl-bricks-bus`
<- chip crates**, with `brick-models`, `brick-kit` and `hw-proof` on a separate
branch that only `brick-proofs` joins. No family depends on a chip; no chip is
named in any kit crate (ING00 9.3a). A cycle between families is a design error:
if `io` needs something from `bus`, move it down.

### 3.2 Why this and not the alternatives

* **Keep everything in `datapath`.** Cheapest, but the crate grows to the whole
  catalogue (30+ bricks) and every brick PR touches one crate's coverage, README
  and changelog, which collides under the two-PRs-in-CI pacing. Rejected for
  anything above the existing 12 primitives.
* **One crate per brick.** Maximum independence, but 40 crates each with BUILD,
  README, CHANGELOG, `required_capabilities.json`, assurance profile and
  analyzer certificate is a large mechanical tax per tiny brick (a full adder).
  Rejected.
* **Family crates (recommended).** Each family has one README, one changelog
  shard directory (`CHANGELOG.d/`, so concurrent slices do not collide), one
  analyzer certificate, and cohesive consumers. The split follows *who uses it*:
  arithmetic with CPUs and GPU lanes; memory with every chip; I/O with the MCUs;
  bus glue with chip-level wiring. If the catalogue outgrows a family, a family
  splits later with the same hash-identical migration.
* **Models outside the builder crates.** Independence by construction beats
  independence by review (2.5).
* **One proofs program.** The existing `ingot4-proofs` shows the pattern; a
  second per-family program would duplicate `cli.rs` and the evidence emitter.
  A family receipt per file keeps diffs local.

### 3.3 Migration of chip crates without breaking their proofs

The invariant that makes this safe: **moving a builder must not change a single
netlist byte**, and the existing receipts already say so, because every row
carries `module-sha`. The migration is therefore *checked by the receipts it
must not disturb*:

1. **Move with shims (slice K2).** Move `arith.rs` and `seq.rs` into
   `hnl-bricks-arith` and `hnl-bricks-mem`. In `hnl-builder::datapath`, replace
   them with `pub use` re-exports (marked `#[deprecated]` in the next minor
   release) so `ingot4-netlist` compiles unchanged. A cycle is avoided because
   `hnl-builder` would then depend on the family crates it re-exports; to avoid
   that, the shims live in a **new thin crate** or in `ingot4-netlist` itself
   (`use hnl_bricks_arith as arith`), and `hnl-builder::datapath` keeps only
   `select` and the register/counter primitives. The slice records which of the
   two it used.
   **Acceptance: `ingot4-proofs check`, `check-cpu` and `check-evidence` pass with
   the committed `receipts/*.txt` and `evidence/hw-claims.json` unchanged,
   byte-identical, and `hnl-verilog` golden tests pass unchanged.** If a moved
   builder differs by one cell the receipts fail; that is the test.
2. **Pin, do not re-prove (slice per brick).** When a brick gets its own claim,
   the chip's `bricks.lock` pins it and the chip's program stops re-running that
   claim. The chip's evidence ids (`gate/ingot4/regfile-16x4/...`) **stay**, now
   emitted as `brick-cite` rows, so `evidence/hw-claims.json` ids, the
   assurance report and `assumptions/ingot4-ids.proposed.json` keep working. If
   an id would change, that is an ING00 section 6 amendment and an owner
   decision, never a side effect.
3. **Chip-specific blocks stay in the chip** until a second consumer exists.
   `ingot4_alu` encodes Ingot-4's op codes; `ingot4_decoder` is a table. They
   keep their chip-scoped claims. What *is* generic inside them (a 4-bit
   add/sub-with-carry slice, a PC with load) is promoted to a brick by a
   separate slice, and the chip block becomes "brick plus chip wiring", with its
   own, now smaller, claim. Promotion is allowed to change the netlist (and so
   the receipts) **only** in a slice whose acceptance is "receipts regenerated,
   diffs reviewed, whole-CPU `check-cpu` still green".
4. **No chip edits while a move is in flight** in the same PR: a slice either
   moves code (hash-identical) or changes it, never both.

---

## 4. The v1 catalogue

Ordering: by *need*, with the bricks shared by the most consumers first
(section 7 turns this into slices). Consumer tags: **4004** = Ingot-4004 (ING04)
and its MCS-4 memory chips; **4M** = Ingot-4M, the polled microcontroller
(Ingot-4004 plus ROM/RAM/port bricks); **8** = Ingot-8 (ING01 section 3);
**8M** = Ingot-8M (ING01 section 5.1); **G1** = the GPU (GPU00); **4** =
today's Ingot-4.

Every card has the same fields: **Params, Interface, Contract, Oracle, Proof,
Sabotage, Consumers**. "Expected rung" is what the receipt will say at the real
instance; twins are always `exhaustive` unless stated. Interfaces are given in
the builder's convention (`Bus` of given width, `Sig` single bit).

### 4.1 Memories, ports and decoders (shared by every consumer; built first)

**`rom-cut` (read port, contents external).**
*Params:* `addr_w` (1..=16), `data_w` (1..=16), `read` in {`async`, `sync1`}.
*Interface:* `addr[addr_w]`, (`clk`, `en` for `sync1`) -> `data[data_w]`; the
brick contains **no storage**, only the port: it is the named boundary where the
outside world (a ROM image, an external EEPROM, a boot ROM) attaches.
*Contract:* a **cut**. Assumes the attached memory behaves as a function of
`addr` (output depends only on the current address; for `sync1`, the registered
address); guarantees the brick adds nothing: `data` is exactly the attached
value, and the address reaches the cut unchanged and stable for the whole access.
The proof is of the port contract, not of any contents; every chip proof that
crosses it states the assumption in the same way PF46 does for Ingot-4's ROM.
*Oracle:* `rom-model` (in `brick-models`): an array of `2^addr_w` words as a
function; the same model drives simulation, lock-step and the refinement proof's
memory abstraction.
*Proof:* exhaustive for `addr_w + data_w <= 24` (it is wires and, for `sync1`, a
register); SAT otherwise. Rung `exhaustive`.
*Sabotage:* address bit swapped; read data bit stuck; `sync1` captures the
address one clock late; `en` ignored.
*Consumers:* 4, 4004, 4M, 8, 8M.

**`rom-image` (contents are a parameter).**
*Params:* `addr_w`, `data_w`, `image` (list of words, any length up to
`2^addr_w`; unlisted words read 0), `read`.
*Interface:* as `rom-cut`, but the storage is a combinational case table
(minimised mux tree) inside the brick. The key's `params` carries
`image=sha256:...`.
*Contract:* `data == image[addr]` for every `addr`; out-of-range reads 0.
*Oracle:* the image itself (`brick-models::rom_model(image)`), plus the Verilog
vote (2.9) as an independent reading of the same table.
*Proof:* **exhaustive over the whole address space** (up to `2^16` addresses
is a few thousand cases per output word): this is the one memory brick where the
contents *are* proved, because the contents are a parameter and so part of the
hash. Rung `exhaustive`.
*Sabotage:* one image word changed; address aliasing (top bit ignored); an
unlisted word reading 1.
*Consumers:* boot ROM (4M, 8M), FPGA profile (PF46 option B), 4001-like ROM when
the image is on-die, golden tests of generated ROMs.
*Note:* a boot ROM is `rom-image` plus software; the software is validated by
lock-step, not by this brick.

**`sram-port` and `ram-model` (the on-die RAM contract).**
*Params:* `addr_w`, `data_w`, `ports` (`1rw` or `1r1w`), `read` in {`async`,
`sync1`}, `rw_collision` in {`old`, `new`, `undefined`} (what a read at the
address being written sees).
*Interface:* `clk`, `we`, `waddr`, `wdata`, `raddr` -> `rdata`. `sram-port` is the
**cut**: like `rom-cut` it is a port with a stated contract, the boundary at which
a silicon SRAM macro (outside our gates, ING01 section 4.2) or a flop array
attaches. `ram-model` is the **verification brick**: a pure model of the
contract as an array, used by simulation, lock-step and every chip proof that
crosses the cut (ING01 section 4.2 lists `ram-model` as a verification brick).
*Contract:* writes take effect at the clock edge when `we`; a read returns the last
value written to that address (or the reset value `0`, if `init: zero` is
declared, otherwise "unconstrained" and a chip proof must not depend on it);
`rw_collision` states the same-address same-clock case; `undefined` means a
chip proof must show it never happens (a proof obligation for the *user*, stated
as an assumption in the receipt).
*Oracle:* `ram-model` itself, and `block-ram` (`packages/rust/block-ram`) as an
independent behavioural implementation to cross-check in simulation.
*Proof:* the port-level claim ("the cut forwards the contract's signals
unchanged") is exhaustive. The model is checked against `ram-flops` (below).
*Sabotage:* write enable ignored; write goes to the wrong address; read-during-
write returns the wrong version for the declared `rw_collision`.
*Consumers:* 8, 8M (data RAM through `bus-mux8`), 4M (RAM via 4002-like chips),
G1 (lane local memory).

**`ram-flops` (RAM built from flops, the small-size form).**
*Params:* as `sram-port`, plus depth `2^addr_w` kept small (say up to 64 words x
8 bits for tapeout, larger for FPGA profiles; the cell count formula is stated in
the builder and **measured**, not assumed, with `examples/cell_counts.rs`).
*Interface:* the `sram-port` interface, implemented with `regfile` cells.
*Contract:* **refines `ram-model`** under the declared `rw_collision`.
*Proof:* twin (`2x2` words) exhaustive; real instance `step` claim by SAT against
the `ram-model` `BvDomain` spec under reset; the `regfile` brick is cited for the
cell array, so this claim only proves the wiring and the collision policy.
Rung `checked`.
*Sabotage:* as `sram-port`; one word's enable shared with its neighbour.
*Consumers:* 4002-like chips (320 bits), 8M small data RAM, FPGA profiles. *Why
flops for small sizes:* a flop array needs no macro, is fully visible to our
proofs, and costs area linearly in bits (an estimate of the order of ten gates
per bit, to be measured); above a few hundred bytes the area makes an SRAM macro
the only sensible silicon choice, and then only the `sram-port` contract is
proved (**the macro is outside our gates**).

**`port-latch`, `input-sync`, `gpio`.**
*Params:* `width` (1..=16); `readback` (bool); `dir` (bool: per-pin direction
register); `sync_stages` (0, 2).
*Interface:* `port-latch`: `clk rst we d[w]` -> `q[w]` (and `rd[w]`); `input-sync`:
`clk pin_in[w]` -> `q[w]` (two flops per bit for metastability); `gpio`
composes them: `clk rst sel we reg_addr wdata[w]` -> `rdata[w]`,
`pin_out[w]`, `pin_oe[w]`, with `pin_in[w]`.
*Contract:* output follows the last written value, 0 after reset; the input is seen
`sync_stages` clocks late; `oe` low means the pin is an input and `pin_out` is
ignored by users.
*Oracle:* separately written Rust register-file-of-ports model; for the 4004 era
the `intel4004-simulator` port behaviour (`WRR`, `RDR`, `WMP`).
*Proof:* twin (`w=3`) exhaustive over state and inputs; real by `step`-equivalence
under reset. Rung `exhaustive` (twin) and `checked`.
*Sabotage:* write enable inverted; reset missing; readback returns the pin rather
than the latch; direction bit stuck.
*Consumers:* 4001/4002 ports (via `mcs4-*`), 8 (`OUT`), 4M, 8M, G1 (debug pins).

**`port-decoder` and `mmio-decoder`.**
*Params:* `addr_w` (1..=16), `table`: list of `(base, size_or_mask, select_index)`
with `size` a power of two and naturally aligned (`port-decoder` is the same with
`addr_w <= 8` and one entry per port). Table goes into `params` by hash.
*Interface:* `addr[addr_w]`, `en` -> `sel[n]`, `hit`.
*Contract:* **total** (every address either selects exactly one device or none,
`hit = 0`) and **disjoint** (at most one `sel` is high), and `sel[i]` is high
exactly for the addresses of entry `i`. The builder *rejects* an overlapping or
misaligned table with a typed error, so a bad table cannot even produce a netlist.
*Oracle:* a table lookup written independently (a sorted interval search).
*Proof:* exhaustive over **all `2^addr_w` addresses** (`addr_w <= 16`): rung
`exhaustive`, which is rare and strong. Disjointness and totality are stated as
two separate claims over the same netlist.
*Sabotage:* two entries overlap (builder must refuse; also a mutant netlist with
shared decode); an off-by-one on a range end; `en` ignored.
*Consumers:* 8M and 4M port space, MMIO for later RV32 MCUs, chip-select
decoding in the MCS-4 memory chips (4004).

**`shift-register`.**
*Params:* `width` (1..=16), `dir` in {`left`, `right`}, `ser_in` (bool),
`par_in` (bool, load), `par_out` (bool).
*Interface:* `clk rst en load ser_in d[w]` -> `q[w]`, `ser_out`.
*Contract:* shifts one place per enabled clock; `load` has priority over shift;
after `w` shifts the serial input appears at `q`.
*Oracle:* a `Vec<bool>` model; for the 4003 the datasheet behaviour (10 bits,
serial in, serial out, parallel out) cross-checked against a separately written
model.
*Proof:* exhaustive for `w <= 10` (state plus inputs fit the budget): so the
**4003-like 10-bit register is fully exhaustive**. Wider by `step` SAT. Rung
`exhaustive`.
*Sabotage:* shift direction swapped; load and shift both applied; `ser_out` taken
from the wrong bit.
*Consumers:* 4003 (4004), UART (transmit shifts out, receive shifts in), SPI,
4M displays.

### 4.2 Timing and serial peripherals (microcontrollers)

**`timer`.**
*Params:* `cnt_w` (1..=16), `pre_w` (0..=16, prescaler), `reload` (bool),
`compare` (bool).
*Interface:* `clk rst en`, `wr_cnt`, `wdata[cnt_w]`, `cmp[cnt_w]` -> `cnt[cnt_w]`,
`overflow`, `match`, with a sticky `flag` and a `clear_flag` input.
*Contract:* the counter increments once every `2^pre_w` enabled clocks; when it
wraps (or reaches `cmp` with `compare`) `flag` sets and stays set until
`clear_flag`; with `reload` it restarts from the written reload value; reset
state is `cnt = 0, flag = 0`. **Defined but unused:** `wr_cnt` and an increment
in the same clock (write wins; stated).
*Oracle:* a counter machine written separately (a `u64` model with explicit
`prescaler` and `flag` variables).
*Proof:* twin (`cnt_w=4, pre_w=2`) exhaustive over all states and inputs; real by
`step` claim under reset and the invariant "prescaler counter `< 2^pre_w`". The
`up_counter` brick is cited for the counter. Rung `exhaustive` (twin) and `checked`.
*Sabotage:* terminal value off by one; flag not sticky; prescaler wraps one early;
`clear_flag` ignored when the counter wraps in the same clock.
*Consumers:* 8M, 4M (as a port peripheral), later every MCU.

**`baud-gen`, `uart-tx`, `uart-rx` (8N1).**
*Params:* `div_w` (1..=16, baud divisor width), `frame` fixed at 8N1 in v1,
`oversample` (rx: 1 for v1, 16 later).
*Interface:* `uart-tx`: `clk rst`, `start`, `data[8]`, `tick` -> `txd`, `busy`;
`uart-rx`: `clk rst rxd tick` -> `data[8]`, `valid`, `frame_err`; `baud-gen`:
`clk rst`, `div[div_w]` -> `tick`.
*Contract:* a transmitted byte appears as start bit (0), 8 data bits LSB first,
stop bit (1), each `div` ticks long; `busy` is high exactly from `start`
acceptance to the end of the stop bit; the receiver samples each bit at the
middle of its window and sets `frame_err` when the stop bit reads 0; a
`valid` pulse delivers a byte exactly once. **Composition claim:** `uart-tx`
into `uart-rx` at equal divisors reproduces the byte (bounded).
*Oracle:* a frame generator in `brick-models` that produces the exact `txd`
waveform for a byte and divisor, written without reference to the netlist; a
bit-sampler for rx.
*Proof:* per-clock `step` claims with invariants (bit counter in range, shift
register consistent); the twin (`div_w=2`) exhaustive over states; whole-frame
behaviour by `bmc(N)` with `N = 10 * div` stated in the label. Rung `checked` and
`bounded(N)`; the loopback is `bounded(N)`.
*Sabotage:* stop bit omitted; data sent MSB first; baud divisor one too long;
receiver samples at the edge instead of the middle; `valid` held two clocks.
*Consumers:* 8M (boot loader and console), 4M (later), every MCU.

**`spi-master`, `watchdog`, `reset-sync`.** (Later in the order; same card
shape.) `spi-master`: mode 0, 8-bit, `div_w` clock divider, `mosi/miso/sck/cs`,
oracle a separately written bit-bang model; sabotage: CPOL swapped, MISO sampled
on the wrong edge. `watchdog`: counter that raises `reset_req` unless a *key
sequence* is written (two distinct values in order), oracle a state-machine model;
sabotage: the first key alone clears it. `reset-sync`: asynchronous assert,
synchronous release over `stages` flops, plus `por` (power-on counter); proof:
reset and release timing by `step` claim, `bmc(stages+2)`; sabotage: release
asynchronous. Consumers: `spi-master` 8M; `watchdog` 8M and later; `reset-sync`
every MCU and tapeout wrapper.

**`fifo`, `irq-controller` (later).** `fifo`: depth/width parameters,
full/empty flags, oracle a `VecDeque` model, proof by invariant "occupancy
<= depth" and `step` claim, sabotage: full flag one entry late (overwrite).
`irq-controller`: single line first, then vectored with priority and masking,
oracle separately written; needed by Ingot-80/51M and the later MCUs, **not** by
the polled first MCUs.

### 4.3 The Ingot-4004 set (from ING04, named here so the kit has them)

The 4004 instruction set needs a few arithmetic and sequencing bricks beyond what
Ingot-4 has, and the MCS-4 memory chips. Instruction-level behaviour belongs to
ING04 and the `intel4004-simulator` oracle; the kit supplies the parts.

**`bcd-adjust4` (DAA).** *Params:* none (4-bit). *Interface:* `acc[4] cy` ->
`acc'[4] cy'`. *Contract:* if `acc > 9` or `cy`, add 6; carry out as the 4004
defines (oracle, below). *Oracle:* `intel4004-simulator` DAA, plus a separately
written decimal-adjust function. *Proof:* 5 input bits: exhaustive. *Sabotage:*
adds 6 at `acc = 9`; ignores `cy`.

**`kbp4` (keyboard process).** Fixed 16-entry code table: maps `0 -> 0`, `1 ->
1`, `2 -> 2`, `4 -> 3`, `8 -> 4`, any other value `-> 15`. *Contract:* exactly
that table. *Oracle:* `intel4004-simulator` KBP and the table as data (this is a
tiny `rom-image` at `addr_w=4`, and the catalogue records that it is built as one
so the proof is the ROM-image proof). *Proof:* exhaustive. *Sabotage:* a swapped
entry; entry 15 read as 0.

**`rotate-cy4` (RAL, RAR through carry), `acc-flags`.** Rotate left/right of the
accumulator through the carry flag; `acc-flags` is the zero/carry set used by
`JCN`. *Oracle:* simulator RAL/RAR; *Proof:* exhaustive (5 input bits); *Sabotage:*
rotate through the wrong end; carry not updated. (These replace parts now inside
`ingot4_alu` and `jcn_taken`; promotion follows 3.3 item 3.)

**`mcs4-rom-port` (4001-like).** *Params:* `image` or cut (`rom-image` or
`rom-cut` at `addr_w=8, data_w=8`), `chip_id` (4 bits), `port_mode` in {`in`,
`out`, `bidir`}. *Interface:* bus-neutral phase strobes (see the note below):
`clk rst`, `phase_*`, `cm`, `nibble_in[4]` -> `nibble_out[4]`, `port_pins[4]`.
*Contract:* the chip answers the `SRC` address when `chip_id` matches, delivers
the addressed ROM byte one nibble per phase, and exposes a 4-bit I/O port with
`WRR`/`RDR` semantics. *Oracle:* `intel4004-simulator` ROM and ROM-port
behaviour plus an independent model of the chip-select protocol. *Proof:* the
brick **cites** `rom-cut`/`rom-image`, `port-latch` and `port-decoder`; its own
claim proves the phase sequencing by `step` SAT and a twin with `addr_w=2`.
*Sabotage:* `chip_id` compared with 3 bits; nibble order swapped; port written
on `RDR`.

**`mcs4-ram-port` (4002-like).** *Params:* `chip_id`, `regs=4`, `chars=16`,
`status=4`. *Interface:* as above plus `ram_out[4]` (the 4-bit output port).
*Contract:* 4 registers x 16 data nibbles plus 4 registers x 4 status nibbles
(320 bits); addressed by `SRC`; `WRM/RDM/WMP/WRn/RDn` semantics; the output port
holds the last `WMP`. *Oracle:* `intel4004-simulator` RAM model (4 banks x 4
registers x 16 characters, with status). *Proof:* cites `ram-flops` and
`port-latch`; own claim by `step` SAT; twin (2 registers x 2 characters).
*Sabotage:* status nibble aliased onto data; write to the wrong register.

**`mcs4-shift` (4003-like).** It is `shift-register` with `width=10`, `ser_in`,
`par_out`, `ser_out`; no new brick, a named instance and an extra twin-free
exhaustive claim (the real instance **is** enumerable).

> **Interface note for ING04.** The MCS-4 bus (a 4-bit multiplexed data bus with
> `SYNC` and `CM-ROM`/`CM-RAM` lines, 8 clocks per instruction) is **ING04's**
> to define. The kit's rule (ING00 9.3a) is that bricks never know a chip. These
> three bricks therefore expose *decoded phase strobes* (`a1 a2 a3 m1 m2 x1 x2 x3`,
> `cm`) and a nibble bus, and a thin `mcs4-bus-adapter` in the `bus` family maps
> pins to strobes. If ING04 chooses a different phase encoding, only the adapter
> changes; the three bricks and their claims do not. This is flagged as a
> coordination point in section 8.

### 4.4 The Ingot-8 set (owned by ING01 sections 3.4 and 3.6; listed so slices exist)

`alu-slice` (4-bit, generate/propagate; the 2-slice 8-bit ALU is composition),
`flags-unit` (zero, sign, parity, carry; parity tree is new), `rotate-unit`
(RLC/RRC/RAL/RAR), `bus-mux8` (14-bit address, 2-bit cycle type, READY),
`seq-fsm` (multi-cycle sequencer from a state table), `decode-pla` (decoder from
the ISA table). Each follows the card shape; their oracles are
`intel8008-simulator` and `intel8008-gatelevel`. Proof methods follow ING01 3.7:
ALU and flags exhaustive, bus and sequencer by SAT miters. Detailed cards belong
to the Ingot-8 spec; this document records only the **kit-side obligations**
(brick claim, models in `brick-models`, sweep) so that Ingot-8 cites rather than
re-proves.

### 4.5 The GPU set (owned by GPU00; kit side)

**`mask-unit`.** *Params:* `lanes` (1..=16), `stack_depth` (0..=8). *Interface:*
`clk rst`, `op` in {set, and, not, push, pop}, `pred[lanes]` -> `mask[lanes]`,
`any`, `all`. *Contract:* the active-lane mask under predicate operations, with
a divergence stack of the given depth (overflow and underflow are *defined*
saturating, never undefined). *Oracle:* a separately written mask machine (bit
vectors and a `Vec` stack); `gpu-core` as a cross-check. *Proof:* twin
(`lanes=3`, depth 2) exhaustive; real SAT plus the stack-pointer invariant (the
Ingot-4 stack proof is the template). *Sabotage:* push without saving; `pop` on
empty returns garbage; `any`/`all` swapped.

**`vga-timing`.** *Params:* `h_visible, h_front, h_sync, h_back`, same for `v_`,
sync polarities (default 640x480@60: 640/16/96/48 horizontal, 480/10/2/33
vertical, giving 800 x 525 clocks per frame). *Interface:* `clk rst` -> `hsync`,
`vsync`, `active`, `x[10]`, `y[10]`. *Contract:* exact counts per line and per
frame; `active` is high exactly in the visible rectangle. *Oracle:* a frame
generator in `brick-models` that emits the sync waveform by arithmetic, written
without a counter. *Proof:* twin (`h` total 8, `v` total 4) exhaustive over all
states; real by `step` claim plus invariants (`x < h_total`, `y < v_total`) and
`bmc(N)` over one line; whole frame `bounded(N)` (stated, `N = 800 * 525` is
beyond SAT, so the label is the line-level bound and the frame claim is by the
inductive invariant). *Sabotage:* sync one clock wide; porches swapped; `active`
off by one at the right edge.

**Lane datapaths** (`alu-lookahead`, adders, `fixed-mul`, per-lane `regfile`):
assembled by GPU00 from the arithmetic and memory families; the kit supplies the
slice-composition claims of 2.7 and the multiplier's `bounded(N)` honesty.

### 4.6 Which consumer needs which brick

| Brick | 4 (today) | 4004 | 4M | 8 | 8M | G1 |
|---|---|---|---|---|---|---|
| regfile, stack, adders, mux, decoder, register, counter (retro-claimed) | x | x | x | x | x | x |
| `rom-cut` / `rom-image` | x (cut) | x | x | x | x | |
| `sram-port` + `ram-model`, `ram-flops` | | x | x | x | x | x |
| `port-latch`, `gpio`, `input-sync` | | x | x | x | x | x |
| `port-decoder` / `mmio-decoder` | | x (chip-select) | x | x | x | |
| `shift-register` | | x (4003) | x | | x | |
| `timer` | | | x | | x | |
| `baud-gen`, `uart-tx`, `uart-rx` | | | later | | x | |
| `reset-sync` | | | x | | x | x |
| `bcd-adjust4`, `kbp4`, `rotate-cy4` | | x | x | | | |
| `mcs4-*` | | x | x | | | |
| `alu-slice`, `flags-unit`, `rotate-unit`, `bus-mux8`, `seq-fsm`, `decode-pla` | | | | x | x | |
| `spi-master`, `watchdog` | | | | | x (later) | |
| `irq-controller` | | | | | later | |
| `mask-unit`, `vga-timing`, lane datapaths | | | | | | x |

---

## 5. How bricks compose

### 5.1 Assume-guarantee at the brick interface

A brick claim has the shape *if its assumptions hold at its ports, its outputs
satisfy its contract*. For a **combinational** brick the assumption is often
empty (the claim is total). For a **sequential** brick, the assumption is the
claim's `Env` predicate (VER18 section 5.4) and its invariant `Inv`, and a
**citing claim must show that its actual connection satisfies them**. Three
composition shapes appear:

1. **Instance in a chip.** `ingot4004` contains an instance of `ram-flops`.
   The chip's wiring (which signals drive `we`, `waddr`, ...) is part of the
   chip's netlist; the brick's claim covers the brick's module, by hash.
2. **Brick in a brick.** `mcs4-ram-port` contains `ram-flops` and `port-latch`
   instances. Its claim cites both claims and proves only the glue (phase
   sequencing, chip-select, which one is written). Citation closure
   (VER18 section 8.8) applies: a brick cannot be emitted unless everything it
   cites is emitted in the same run.
3. **Cut.** `rom-cut` and `sram-port` are interfaces whose other side is *not* a
   claim but an **assumption** the chip states (the memory behaves per the
   contract). The proof composes against `rom-model` and `ram-model`.

### 5.2 The refinement proof of a chip with brick claims

Today (VER18 section 10.1) the whole-CPU `refine` is a **monolithic** miter over
the entire flattened netlist: it needs no composition argument, and "the report
MUST NOT describe the whole as composed from proved blocks" until the
compositional run exists. The kit makes the second step possible:

* **Abstract-block substitution.** In the chip's netlist, replace each instance
  of a cited brick by the brick's *specification circuit* (the `BvDomain` model
  lowered to an AIG), with outputs `dom ? spec : fresh` where `dom` is the
  brick claim's own `Env`/`Inv` evaluated at that instance's inputs and state
  (VER18 section 10.1, step 3; a spec applied outside `dom` would be unsound).
  Prove the chip `refine` on the abstracted netlist. The SAT problem is smaller
  because a 16 x 4 register file or a 320-bit RAM collapses into a few
  model nodes.
* **Link.** Brick claims (cited) plus the abstracted `refine` imply the
  whole. Per VER29 section 14, the monolithic and compositional verdicts are
  **compared on the same chip**; they must agree. The first chip to do both is
  the check that the brick claims were stated strongly enough, and it should be
  Ingot-4, because both exist there in one repository.
* **What must still be proved at chip level** (a brick claim does not cover these):
  1. **Wiring.** Every port connected to the right signal, widths right, no
     floating input; VER18 condition 3: all glue logic lives in a named glue
     module with its own claim.
  2. **Brick assumptions discharged.** For every instance, the chip's actual
     inputs satisfy the brick's `Env` and the state satisfies `Inv` (typically via
     one all-state 1-inductive invariant of the chip).
  3. **Control.** Decode table, sequencing, which brick operation is requested
     each clock; this is the chip's own refinement against its ISA machine.
  4. **Reset.** Every chip flop reaches its documented state; brick reset claims
     are cited, the *interconnection* of reset is the chip's.
  5. **Timing contract.** CPI (clocks per instruction) at the chip level,
     including bus phases and READY behaviour.
  6. **Cut assumptions.** The memory and port contracts (ROM function of
     address; RAM per `ram-model`; external pins) stated as assumptions on the
     chip's evidence, with a rung that never exceeds them.
  7. **Whole-chip invariants** that mention several bricks at once (for example
     "the stack pointer is never 3 and the PC is in range").

### 5.3 Composition inside the kit, honestly stated

A parameterised composition (a memory of `n` banks, an N-slice adder) is only
as strong as the instances proved. Slice composition (2.7) proves *this* N; the
kit does not claim "for all N". Where a chip needs an N not in the receipt, the
chip's proofs program adds the instance to the family's parameter list (a
slice-sized change) rather than inventing a parametric argument.

---

## 6. Microcontroller readiness

A microcontroller is a CPU core, program memory, data memory, peripherals, a
reset and clock path and, later, interrupts. With the kit it is **assembly**:
every part is a brick with a claim, and the MCU's own proof is the composition
of section 5 plus the MCU wiring. Three consumers are planned in parallel,
decided by the owner (either microcontroller may come first, and Ingot-8 will be
built too):

* **Ingot-4M**: Ingot-4004 (ING04) plus the MCS-4-style bricks, **polled**: ROM
  and RAM chips, ports, a timer register read through a port.
* **Ingot-8** (ING01 section 3): the 8008-compatible core with RAM and ports.
* **Ingot-8M** (ING01 section 5.1): Ingot-8 plus on-chip peripherals on the port
  space.

### 6.1 The full set of bricks an MCU needs

| MCU part | Brick(s) | Ingot-4M | Ingot-8M | Notes |
|---|---|---|---|---|
| CPU core | Ingot-4004 / Ingot-8 (chip crates, not bricks) | x | x | The only part that is chip-specific |
| Program ROM | `rom-image` (on-die) or `rom-cut` (external) | x | x | Boot ROM = image + loader |
| Boot ROM | `rom-image` | optional | x | 16-64 bytes |
| Data RAM | `ram-flops` behind `sram-port` | x (4002-like, 320 bits) | x (256 B) | Macro on silicon beyond a few hundred bytes |
| GPIO / ports | `port-latch`, `gpio`, `input-sync` | x (4001/4002 ports) | x | The `OUT p` / `IN p` space on Ingot-8 |
| Port decoder | `port-decoder` (and `mmio-decoder` later) | x (chip select) | x | Proved total and disjoint |
| Timer | `timer` | x (polled flag) | x | Overflow flag read through a port; no interrupt |
| Serial | `shift-register`, `baud-gen`, `uart-tx`, `uart-rx` | later | x | The UART is the demo: print over serial |
| SPI | `spi-master` | | later | |
| Reset and clock | `reset-sync`, power-on reset | x | x | Clock source is outside the chip |
| Watchdog | `watchdog` | optional | optional | After the timer |
| Interrupts | `irq-controller` | later (4004 has no IRQ pin) | later (Ingot-80 first) | **Not in the first MCUs**: polled keeps the core proofs unchanged |
| Wiring and composition proof | MCU top module, abstract-block `refine` | x | x | Section 5.2 |

### 6.2 Which first MCU each brick unlocks

The point of the table is that the **shared bricks unlock all three consumers**,
so the order of brick slices (section 7) is independent of the owner's choice of
MCU order.

| Brick | Unlocks (first moment it is usable) |
|---|---|
| `rom-cut`, `rom-image` | Ingot-4004 with a ROM chip; Ingot-8 and Ingot-4M code memory; both boot ROMs |
| `sram-port`, `ram-model`, `ram-flops` | Ingot-8 whole-chip proof (RAM contract); Ingot-4M data RAM; Ingot-8M SRAM |
| `port-latch`, `gpio` | the first visible output of every MCU (blink); the 4001/4002 ports |
| `port-decoder` | adding a second peripheral without a re-proof on every MCU |
| `timer` | a real "wait" instead of counting instructions; both MCUs |
| `shift-register` | the 4003 and the UART together |
| `uart-tx`, `uart-rx` | Ingot-8M's console and loader; Ingot-4M's later serial |
| `reset-sync` | the tapeout wrapper of any chip |

### 6.3 What the owner decides, and what it changes

The owner has said either order is fine and that Ingot-8 will be built too. The
brick order of section 7 is therefore chosen to be **right for either**: the
bricks shared by all three consumers come first; the only bricks that serve one
consumer (the MCS-4 chips for Ingot-4M, `bus-mux8` and `seq-fsm` for Ingot-8,
the UART for Ingot-8M's console) follow, in an order that can be changed freely
without touching the shared ones.

---

## 7. Slice plan

One PR per slice. **Haiku** marks a mechanical slice with a precise recipe and a
mechanical acceptance test (a hash that must not change, a checklist a script
verifies). **Sonnet** marks design work: a new mechanism, a new proof shape, a
spec-vs-oracle judgement. Sizes are source plus test lines, rough. Every slice
carries the usual: tests at 95%+, literate headers, README and `CHANGELOG.d/`
shard, `/security-review` before the push, `/babysit-pr` after.

**CI pacing.** At most **two PRs in CI at once**, so the plan is a sequence of
*waves*, each wave at most two slices that do not touch the same crate or the
same receipt file. A slice may start (be written) before its predecessor merges
only if it does not depend on its files; it is *pushed* when a CI slot is free.

### 7.1 Kit mechanisms (first)

| # | Slice | Who | Size | Depends on | Acceptance |
|---|---|---|---|---|---|
| **K1** | **Brick key, receipt trailer, lock file, `check-lock`.** New `brick-kit` crate: `BrickKey`, canonical `params`, lock parser/checker (bytes in, verdict out), the `brick` and `contract` trailers and the `brick-cite` row kind in `hw-proof` receipts, and the independent parser in `ca-assurance-report`'s `hardware_receipts.rs`. Begins with the id-grammar check of 2.1 and records its result | Sonnet | L: 1,400 | this spec | Existing `ingot4-proofs check*` unchanged byte for byte; a fixture brick receipt round-trips; lock mismatch (hash, pin, missing row, rung too low) each rejected with a typed error; a hostile lock-file corpus (every position) never panics; spec amendments to VER18 section 8.2 listed |
| **K2** | **Crate split, hash-identical.** Create `hnl-bricks-arith` and `hnl-bricks-mem`, move `arith.rs`/`seq.rs`, shims per 3.3 item 1; BUILD files for the new crates in leaf-to-root order | Haiku (Sonnet if a hash differs) | M: 400 moved, 300 new | none (parallel with K1) | `ingot4-proofs check`, `check-cpu`, `check-evidence` and `hnl-verilog` golden tests pass with **no receipt or golden change**; `cargo build --workspace` green; every moved file's tests pass in the new crate |
| **K3** | **Brick template and `conform`.** `brick-models` and `brick-proofs` skeletons, the `prove(params)` registration pattern, independence test (2.5), the checklist of 2.11 as a command, one fully worked brick (`ripple-adder` at `w=4`, its twin `w=2`) | Sonnet | L: 1,500 | K1, K2 | `conform` passes for the worked brick and **fails** for four planted defects (model imports builder, missing control, missing contract, lock not pinned) |
| **K4** | **Sweep harness.** Generalise `ingot4-netlist/tests/test_sabotage.rs` (`survivors`) into a kit tool: every single-cell mutation, equivalent-mutant proof by miter, a sweep report, mutation-score gate | Sonnet | M: 700 | K3 | Reproduces "ALU 0 survivors" on the existing ALU; a planted equivalent mutant is reported `equivalent` with a DRAT-checked proof; a planted live mutant fails the gate |
| **K5** | **Verilog votes for bricks.** A corpus hook so each brick instance adds a design to `hnl-verilog-votes` (the corpus is data), results recorded | Haiku | S: 250 | K3 | Corpus gains the worked brick; `check` regenerates and compares; no change to existing 22 results |
| **K6** | **Warrant contract link.** `contracts/<name>.warrant` under `profile hardware`, the evaluator-vs-native-vs-`BvDomain` three-way agreement test, fill the `contract` sha | Sonnet | M: 600 | K3 and VER04w slice 4 (PR #21537) merged | Worked brick's `add_c` contract evaluates equal to both models on all 512 inputs; mutated contract rejected. Until the dependency merges the slice is *not started* and bricks carry `contract: pending` |

### 7.2 Bricks, in dependency and sharing order

Waves are the recommended **practical order**. The shared bricks come first and
unblock Ingot-4004's memory chips, both MCUs, Ingot-8 and the GPU in parallel;
consumer-specific bricks follow.

| # | Slice | Who | Size | Depends on | Acceptance |
|---|---|---|---|---|---|
| **B1** | **Retro-claims for the existing primitives.** Claims, models, twins and sweeps for `full-adder`, `ripple-adder` (w2, w4, w8), `incrementer`, `decrementer`, `subtractor`, `equal`, `is-zero`, `mux-tree`, `decoder`, `register`, `up-counter`; move `regfile` and `stack` claims from chip-scoped to brick-scoped and pin them from `ingot4`'s lock | Haiku (recipe from K3's worked brick), one PR per family of 3-4 bricks if too big | L: 1,600 across 2 PRs | K3, K4 | Each passes `conform`; Ingot-4's `regfile` and `stack` ids stay as `brick-cite` rows; the chip's `check-evidence` ids unchanged; chip receipt shrinks by the moved rows |
| **B2** | **`rom-cut`, `rom-image`, `rom-model`.** | Sonnet (first memory contract, defines how a cut is stated) | M: 700 | K3 | Image proved over every address at `addr_w=8`; a one-word image mutation caught; the cut's contract written once and referenced by Ingot-8 and 4004 specs; votes show the image in Verilog |
| **B3** | **`sram-port`, `ram-model`, `ram-flops`.** | Sonnet | L: 1,100 | B1 (`regfile`), B2 (cut wording) | `ram-flops` refines `ram-model` for each `rw_collision`; `block-ram` agrees with `ram-model` in simulation; twin exhaustive; cell counts measured and written in the README |
| **B4** | **`port-latch`, `input-sync`, `gpio`.** | Haiku | M: 600 | K3 | Twin exhaustive; 4004 `WRR/RDR/WMP` directed vectors from `intel4004-simulator` replay; reset and readback sabotage rejected |
| **B5** | **`port-decoder`, `mmio-decoder`.** | Sonnet (table-as-parameter and the builder refusing overlap) | M: 700 | K3 | Exhaustive total and disjoint over all `2^addr_w`; overlapping and misaligned tables rejected by the builder; both mutated decoders rejected |
| **B6** | **`timer`.** | Sonnet | M: 800 | B1 (`up-counter`), B4 | Twin exhaustive over all states; invariant base and step; five named sabotages rejected; oracle counter agrees on random streams |
| **B7** | **`shift-register`** (including the 4003-like 10-bit instance, exhaustive on the real instance). | Haiku | S: 400 | K3 | Real 10-bit instance exhaustive; direction and load-priority sabotage rejected |
| **B8** | **`baud-gen`, `uart-tx`, `uart-rx`**, frame-generator oracle, loopback `bounded(N)` claim. | Sonnet | L: 1,500 | B6, B7 | Receipt states `N` in the label; frame generator oracle matches the netlist on every byte at two divisors; all five sabotages rejected; the loopback claim rejects a one-tick-off divisor |
| **B9** | **`reset-sync`, power-on reset.** | Haiku | S: 300 | K3 | Release timing claim; asynchronous-release sabotage rejected |
| **B10** | **4004 arithmetic and sequencing:** `bcd-adjust4`, `kbp4`, `rotate-cy4`, `acc-flags` (promotion per 3.3 item 3 only if ING04 asks) | Haiku | M: 600 | K3 | Each exhaustive; simulator DAA/KBP/RAL/RAR vectors replay; if promoted, `ingot4` receipts regenerated and reviewed |
| **B11** | **`mcs4-rom-port`, `mcs4-ram-port`, `mcs4-shift`, `mcs4-bus-adapter`.** | Sonnet | L: 1,800 across 2 PRs | B2, B3, B4, B5, B7, ING04's bus text | Each cites its component claims (closure green); `intel4004-simulator` ROM, RAM and port behaviour replays; chip-select sabotage rejected |
| **B12** | **Ingot-8 kit set:** `alu-slice`, `flags-unit`, `rotate-unit`, `bus-mux8`, `seq-fsm`, `decode-pla` | Sonnet (one PR per two bricks) | XL: 3,500 across 3 PRs | K4, B1, B3 | As ING01 3.7: ALU and flags exhaustive; bus and sequencer SAT; consumed by `ingot8-*` |
| **B13** | **`spi-master`, `watchdog`** | Haiku | M: 700 | B6, B7 | Directed waveform vectors; key-sequence sabotage rejected |
| **B14** | **`mask-unit`, `vga-timing`** | Sonnet (frame bound statement), independent of everything above except K3 | M: 900 | K3 (and GPU00's parameter list) | As 4.5 |
| **B15** | **`fifo`, then `irq-controller`** (later, not in the first MCUs) | Sonnet | M each | B1, B3 | As 4.2 |

### 7.3 Recommended waves (two PRs in CI at once)

| Wave | PR 1 | PR 2 | Why |
|---|---|---|---|
| 1 | K1 (receipt, key, lock) | K2 (crate split) | Independent crates; K2's receipts-unchanged test is the safety net for everything after |
| 2 | K3 (template, `conform`) | K5 (votes hook, written against K3's skeleton only after K3's design is agreed: start K5 when K3 is in review) | |
| 3 | K4 (sweep) | B1a (retro-claims, arithmetic) | B1 needs the sweep tool for its acceptance |
| 4 | B1b (retro-claims, `regfile`/`stack` moved to brick scope) | B2 (`rom-cut`, `rom-image`) | First chip-citable evidence; ROM cut defines the cut language |
| 5 | B3 (`sram-port`, `ram-model`, `ram-flops`) | B4 (`port-latch`, `gpio`) | The two shared memory/port bricks every consumer needs |
| 6 | B5 (`port-decoder`) | B6 (`timer`) | Completes the shared set except serial; **after this wave all three consumers can start their chip-level work** |
| 7 | B7 (`shift-register`) | B9 (`reset-sync`) | Small; unblocks UART and the tapeout wrapper |
| 8 | B8 (UART) | B10 (4004 arithmetic) | |
| 9 | B11a/b (MCS-4 chips) | B12a (Ingot-8 kit set, part 1) | Consumer-specific; either may swap with the other; the owner's MCU order only reorders waves 9 onward |
| 10 | B12b/c | B13 / B14 | |
| later | K6 (when VER04w slice 4 merged), B15 | | K6 may slide earlier into any wave with a free slot once its dependency merges |

**Parallelism summary.** Within a wave the two slices touch disjoint crates. K2
and K1 are independent; B4, B7, B9, B10 and B14 depend only on K3 and can be
written alongside anything. B2 to B6 are the critical path to "all consumers
unblocked": six slices, three waves after the tooling. B8 and B11 to B13 are
parallel across consumers. Haiku slices (K2, K5, B1, B4, B7, B9, B10, B13) can be
drafted in parallel by separate sessions; only CI is serialised.

**Definition of done for the kit (v1).** The catalogue of section 4 up to and
including B9 and B10 is `validated` per 2.11; Ingot-4 cites `regfile`, `stack`
and the arithmetic bricks through `bricks.lock` with its receipts and evidence
ids unchanged; the abstract-block `refine` run of 5.2 is done once on Ingot-4 and
agrees with the monolithic verdict (that run is a separate chip slice, not a
brick slice).

---

## 8. Owner questions

The MCU order question is closed: either order, Ingot-8 will also be built, and
this plan serves all three. Open items:

1. **Brick id family.** Accept `gate/brick/<name>/<params-slug>/<obligation>`
   as the id shape (an ING00 section 6.1 amendment and a row for
   `assumptions/evidence-kinds.json`)? Slice K1 checks feasibility first; the
   alternative is chip-style ids with the family program as the "chip".
2. **Crate layout.** Accept four family crates plus `brick-kit`, `brick-models`
   and one `brick-proofs` program (section 3)? The alternative (everything stays
   in `datapath`) is cheaper now and costs merge friction as the catalogue grows.
3. **How faithful are the 4001, 4002 and 4003 bricks?** Recommended: *functional*
   fidelity (their behaviour per instruction, with phase strobes), not pin-level
   timing or electrical behaviour. Pin-level timing would add a layer ING04 may
   or may not want.
4. **On-die RAM limit for tapeout.** At what size does a flop RAM stop being
   acceptable and an SRAM macro take over (the macro is outside our gates)?
   Recommended: decide after B3 measures the real cell counts.
5. **Warrant contracts mandatory for v1?** Recommended: required for `validated`
   once VER04w slice 4 is merged (K6), `contract: pending` before; the
   alternative is to wait for slice 4 before tagging anything `validated`.
6. **Enumeration budget.** The existing budget is 24 bits (`enum-bits 24`).
   Raising it (for example to 28) would make more real instances exhaustive at
   the cost of CI time; keep 24 unless B3 or B8 show a brick missing it by a
   few bits.
7. **Who owns the MCS-4 bus phase encoding?** Not an owner decision, but a
   coordination point: ING04 and this document must agree on the phase-strobe
   interface of 4.3 before B11 starts.

---

## 9. Differences from ING01 (proposals, need owner acceptance)

* ING01 4.1 leaves "splitting `datapath` out of `hnl-builder`" to the first brick
  PR; this document decides it (section 3) and makes it a separate, hash-
  identical slice (K2).
* ING01 4.1's brick claim key gains an explicit `version`, canonical `params` and
  a `contract` digest, and a defined citation mechanism (`bricks.lock`,
  `brick-cite`).
* ING01 4.2 places `sram-port` at rung "2M"; this document moves `sram-port`,
  `ram-model` and `rom-cut` ahead of that, because Ingot-8's whole-chip proof
  needs the memory contract and Ingot-4004's memory chips need the same bricks.
* ING01 section 5 treats Ingot-8M as the first MCU; this document plans Ingot-4M
  and Ingot-8M as consumers of the same shared bricks, per the owner's decision,
  without ranking them.
* ING01 4.2's `decode-pla` and `isa-table` are untouched here; this document only
  records their kit-side obligations.

## 10. Non-goals

* No implementation: this document adds no code.
* No parametric ("for all W") brick claim; claims are per instance (2.4, 5.3).
* No pin-level or electrical modelling of the MCS-4 chips (question 3).
* No SRAM macro contract beyond the port (`sram-port`); the macro itself is
  outside our gates.
* No change to `ING00` section 2.1, `PF46` section 4.3, `GPU00` or `ING04`.
* No claim of `proved`; the ceiling is `checked` (and `exhaustive`) with the
  `tcb.*` assumptions of VER18 section 9 still open.
