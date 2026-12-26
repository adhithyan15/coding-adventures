# ING00 - Ingot: a family of our own CPUs, built from gates, with machine-checked evidence

**Status:** Draft for owner review (issue #20795; epic #20816). Spec only: no
code changes with this document.
**Owner decisions (2026-12-07):** the name is **Ingot** (first chip: Ingot-4,
specified in [PF46](PF46-ingot-4-cpu.md)); licence **MIT** for everything; **all new Ingot
work is in Rust**; ports of the kit to other languages are deferred (#21024).
**Depends on (read first):** PF46 (Ingot-4), `gate-netlist-format`,
[VER13](VER13-assumption-catalogue.md) (assumption catalogue),
[VER29](VER29-layer-contract-linking.md) (layer contract linking),
[VER31](VER31-tiered-release-standard.md) (claim ladder), the planned VER18
(hardware proof, #20796).
**Tracking:** GitHub issues, not this file. This spec states *what* and *why*;
the epic (#20816) and its child issues say *who and when*.

---

## 0. The one-paragraph version

Ingot is a ladder of small CPUs that we design ourselves, wire ourselves out of
our own gate cells, and then *check* with machines rather than trust. The
bottom rung, Ingot-4, runs a subset of the 4004 instruction set and is small
enough to prove thoroughly. Each rung above it is a bigger, harder chip that
**forces one new verification technique** (a pipeline forces refinement under
flush; interrupts force k-induction; and so on). The chip-independent tools
(netlist format, builder, simulator, lock-step harness, proof engine, Verilog
writer, Warrant linking) are written **once**, as a kit, so that a new chip is
mostly *data*: a block wiring, an ISA step model, a port map and a golden
corpus. The end goal of the first milestone is one fully validated stack:

```
Nib source -nib-compiler-> bytes -> Ingot-4 netlist (Rust sim) == lock-step ==
                                    intel4004-simulator / intel4004-gatelevel (Rust)
        blocks:  exhaustive (domain: full) + SAT/DRAT, with sabotage controls
        whole chip: reset proof, inductive invariants,
                    netlist refines the Warrant ISA machine   (rung: checked)
        published contract: ingot4 ISA step (VER29)  -> software proofs cite it
        Verilog -> Verilator lint, Yosys equivalence (external votes) -> Tiny Tapeout
```

Everything below is the detail behind that picture, including what we do *not*
claim.

---

## 1. Purpose, naming and IP rules

1. **Purpose.** Teach, by building, how a computer is made and how each layer
   can be *evidenced*: from NAND gates, to blocks, to a CPU, to the software that
   runs on it. The artefact is a chain of checks, not a chip for its own sake.
2. **ISA-compatible subsets, original designs.** A chip executes a *subset* of
   a historical instruction set (the public ISA description is a behavioural
   contract). Every netlist, builder and proof is our own work from our own gate
   library. We never copy a layout or a schematic.
3. **Our own names.** Products are named `Ingot-<n>`, `Ingot-G<n>` and so on.
   **Never** use a vendor name ("Intel 4004", "8008", "MCS-4", "ARM", "MIPS") as
   a product name, and never use vendor logos or die imagery. Saying that a chip
   "executes a 4004-compatible instruction subset" or "is RV32I-compatible"
   (RISC-V is an open standard) is an accurate ISA statement and is fine.
4. **Trademark check.** A first **web screen** was done on 2026-12-17 at the
   owner's request. It searched public aggregator mirrors of the USPTO record
   (Justia, Alter, Trademarkia) and the general web. It is **not** a formal
   clearance search: the USPTO and EUIPO registers were not queried directly,
   and it is no legal opinion. What it found:
   * no live mark "INGOT" for processors, chips or computer hardware (Nice
     class 9), and no product named Ingot-4, Ingot-8 or Ingot-G1;
   * a live mark "INGOT" for jewellery (Reg. No. 1584556, class 14), which is
     unrelated goods;
   * an "INGOT" mark of Applied Information Systems (Reg. No. 2064440),
     cancelled in 2004;
   * old Siltec marks for silicon ingot and wafer machinery, not word marks
     for "INGOT";
   * "ingot" is the generic industry word for a silicon crystal. That lowers
     the risk of conflict but makes the name weak as a mark of our own.

   The owner is not tied to the name: if a conflict appears, the family is
   renamed. A direct register search before any public page, `info.yaml` or
   tape-out metadata uses the name remains an **owner action**.
5. **Licence: MIT, for everything** (owner decision, 2026-12-07): every kit
   crate, every chip crate and the Tiny Tapeout package. This also satisfies
   VER31 release floor F9 (manifest licence `MIT` plus a `LICENSE` file). It
   replaces the earlier Apache-2.0 default of PF46 Q1. Tiny Tapeout requires an
   open-source licence on submitted designs; MIT is one.
6. **Honesty rule.** Claims use the rung names of VER31 section 4 and nothing
   stronger. Today hardware tops out at `checked`, never `proved` (section 3.1).

---

## 2. The ladder

Each rung is a separate spec when it is time to build it. The column on the
right is the point of the rung: the verification idea it forces us to learn.

| Rung | Chip (ISA family it is compatible with) | New thing it forces |
|---|---|---|
| 1 | **Ingot-4**: 4-bit, 4004 subset (PF46) | Stuttering refinement (1-2 clocks per instruction); inductive invariants for the stack and register file; the whole proof stack end to end |
| 2 | **Ingot-8**: 8008 subset, running **Oct** (our 8-bit language) | RAM and I/O as **cut ports**: the memory is outside the netlist and the proof assumes only its port contract. Last rung where block enumeration is exhaustive over the full operand width |
| 3 | An **8080-class** chip | Interrupts and multi-cycle control: bounded model checking and **k-induction** |
| 4 | One **16-bit** chip (an 8086-class or a 68000-class design, one of them) | Microcode or privilege levels as a proof obligation |
| 5 | An **ARM1-class** chip | The first **pipeline**: refinement under flush |
| 6 | A **MIPS-class** chip | Forwarding and stalls: **Burch-Dill** flushing refinement |
| 7 | **RV32I** | A complete modern ISA as a Warrant machine; compliance suites as extra votes |
| 8 | **RV32IM** with a pipeline and caches | Cache and multiplier verification; cache-timing in the VER13 `uarch.*` layer |
| 9 | **RV64** with an MMU | Address translation and privilege as proof obligations |

Rungs 3-9 are a direction, not a schedule. Each one is started only when the
one below is `checked` and its contract is published (milestones, section 7).

### 2.1 The GPU branch

Beside the CPU ladder is a small branch, **Ingot-G1**, the smallest GPU we can
make honestly: a **beam-racing shader array**. It draws a VGA frame without a
frame buffer by computing each pixel's colour *as the beam passes it*.

```
   shared:   fetch / decode / PC   ---- one instruction stream for all lanes
             VGA 640x480@60 timing generator (hsync, vsync, blanking, x, y, frame)
   per lane: 8-bit datapath, 4 registers, per-lane x / y / frame inputs,
             per-lane execution MASK (predication)
   4 lanes x 8 bits; each lane's colour is shifted out as the beam passes
   shaders:  straight-line, at most about 16 instructions, from external ROM;
             no RAM
```

The new proofs Ingot-G1 forces: **lane non-interference** (one lane's registers
never influence another's colour), **mask semantics** against a Warrant *vector*
machine (a masked lane retains its old value; an unmasked lane takes the
scalar result), and a **timing contract** (the sync pulses and blanking
intervals are exactly the VGA numbers, so a real monitor locks on). Its
detailed design is [GPU00](GPU00-ingot-g1.md) (#21023). After it, an **SIMT
compute core with external RAM** is the natural next step on the GPU branch.

---

## 3. The guarantee chain

What we can honestly say about a chip is a *chain*, and each link has a name:

```
 gates  --exhaustive-->  blocks  --sat-drat-->  netlist refines  --VER29 contract id-->  software
 (cell                  (truth tables /         the Warrant ISA   (a published claim       (a Nib
 semantics)              miters per block)      machine            software proofs cite)    program)
```

1. **Gates to blocks.** Small blocks (adder, ALU, decoder) are checked against a
   Rust reference on **every** input where the space is small enough
   (`exhaustive`, `domain: full`), and by a SAT miter with a **DRAT**
   certificate verified by our own `drat-check` where it is not. Each proof has
   a **sabotage control**: a deliberately broken netlist that the same proof must
   *reject*, and a recorded replay of the counterexample.
2. **Blocks to netlist.** The whole chip is checked against the **ISA step
   model**: a Warrant `machine` (single source of truth) that has a Rust
   `BvDomain` form. The relation is *stuttering refinement*: one ISA step
   corresponds to one or two clocks, picked by the fetch-phase bit, and the
   abstraction function maps netlist state to ISA state. Invariants (stack
   pointer is 0..2, the phase bit agrees with the instruction register, and so
   on) are proved inductively and used by the refinement proof. A **reset proof**
   shows every state bit reaches its documented reset value.
3. **Netlist to software.** The ISA step claim is published as a VER29 contract
   (id in section 6.4). A software layer (a Nib compiler pass, a golden Nib
   program) cites the contract id and builds its own per-run proof on top of it.

### 3.1 Where each claim sits on the ladder

VER31 section 4 orders claims `tested < bounded(N) < exhaustive < checked <
proved`. For hardware:

| Link | Rung it can reach today | Why it stops there |
|---|---|---|
| a block compared on all inputs | `exhaustive` (needs `domain: full`) | A finite domain was fully enumerated. |
| a block or chip SAT miter, UNSAT, with a DRAT certificate that `drat-check` accepts | `checked` | The certificate is checked, but by our own checker. |
| whole-chip step refinement | `checked` | Same: it rests on the encoding and the checker. |
| a golden program through the lock-step harness | `tested` | A finite set of runs. |

**`proved` is out of reach for hardware today.** Two assumptions stay open in
the VER13 catalogue and are the reason: `tcb.drat.checker-correct` (nobody has
proved `drat-check` correct) and `tcb.bitblast.encoding-correct` (nobody has
proved that the HNL-to-AIG-to-CNF translation preserves meaning). Closing them
is LRAT certificates checked by the kernel (#20814). Until then every hardware
claim in this repository says `checked` at best, and the README, product page
and tape-out documents must say so.

### 3.2 What Ingot-4 cannot do (honest scope)

Ingot-4 **cannot host an operating system**. It has no RAM, a 3-deep return
stack that wraps silently, no interrupts, no privilege, and no I/O instructions.
What we build now is the **contract mechanism**: a netlist bound to an ISA model
bound to a published claim that software proofs cite. Later chips plug into the
same mechanism, and only the later chips (a RAM-backed Ingot-8, then the 8080
class and up) can carry a real runtime.

---

## 4. The chip kit and the chip contract

This is the key section. A new chip should cost *data and wiring*, not a new
proof engine. The generic pieces are Rust crates in `code/packages/rust/`
(unless noted). Status is as of 2026-12-07; "planned" means no crate on main yet.

### 4.1 The kit (written once)

| Crate | What it is | Issue |
|---|---|---|
| `gate-netlist-format` (exists) | The HNL data model. Gains `flatten()` (hierarchy to flat) and well-formedness rules **R8, R9, R10, R13** so that a netlist is rejected early if it has, for example, undriven nets or combinational loops | #21016 |
| `hnl-flat` | **HNLF**, the canonical flat netlist format (spec `hnl-flat-format.md`): integer ids, one byte spelling per netlist, one driver per id and no combinational loop *by construction*. It is the file simulation, `hnl-aig`, proofs, Verilog and Tiny Tapeout bind to; the design identity is `hnlf-sha256:<hex>`. HNL JSON stays as authoring and interchange, behind the strict reader (owner decision 2026-12-07) | #21039 |
| `hnl-builder` | A typed Rust builder for netlists: ports, buses, cell instances, a block hierarchy; deterministic output so netlists are reviewable and hash-stable | #21018 (hierarchy #20798) |
| `hardware-vm::hnl` | A **cycle-accurate** HNL simulator (flops, reset, combinational settle) inside the existing `hardware-vm` crate | #21017 |
| `cpu-lockstep` | Runs N machines on the same program and compares per-instruction traces; first-divergence report; mutation-test hook. Chips supply *oracle adapters* | #20807 |
| `hnl-aig` | Lowers HNL to an and-inverter graph; flops are **cut** to (state, next-state) pairs | #20799 |
| `hw-proof` | The proof engine, see 4.2 | #20800, #20801 |
| `hnl-verilog` | HNL to structural Verilog; Verilator lint and Yosys votes | #20809 |
| Warrant Rust-lane profile | `Bits<N>`, `machine` / `refines`, HNL binding (section 5) | #20810, #20811, #20812 |
| VER29 linking | Publishing and citing the ISA step contract | #20813 |

Already existing and reused: `cdcl-sat`, `drat-check`, `warrant-ir`,
`warrant-grammar`, `intel4004-simulator`, `intel4004-gatelevel`,
`nib-compiler`.

### 4.2 `hw-proof`, in one picture

```
            netlist (HNL)                      ISA step model (BvDomain)
                 |                                       |
        hnl-aig: flops cut to                 same model, other domain:
        state s, next-state s'                concrete  |  AIG
                 |                                       |
                 +---------------- BvDomain -------------+
                           (one definition, two readings)
                                      |
        exhaustive (domain: full)   miter + CNF + CDCL   k-induction / invariants
        every input, concrete       UNSAT + DRAT cert    over (s, s')
                                      |                        |
                              drat-check accepts?     reset proof, variable-cycle
                                      |               refinement
                              sabotage control: a broken netlist must fail;
                              the counterexample is replayed on the simulator
                              receipts: generated and re-checked by a `check` bin
```

Capabilities, as the issues scope them:

- **`BvDomain`**: a bit-vector domain with two interpretations. In the
  *concrete* one it evaluates on numbers (fast, used for exhaustive checks and
  replay); in the *AIG* one it builds a circuit (used for SAT). The ISA step
  model is written **once** against the trait and used in both.
- **Exhaustive** with `domain: full`: the claim records that the whole finite
  domain was enumerated, which is what VER31 requires before it will say
  `exhaustive`.
- **Miter + DRAT + `drat-check`**: equivalence by SAT, with the certificate
  verified by our checker.
- **Sabotage and replay**: every proof ships a mutant it must reject, and a
  counterexample it must reproduce on the concrete simulator.
- **Reset proof**: from the reset input, every state bit equals its documented
  reset value after one clock.
- **k-induction**: for properties over many cycles (later rungs).
- **Variable-cycle refinement**: the abstraction function with a
  cycles-per-instruction function (Ingot-4: 1 or 2).
- **Receipts**: each proof writes a receipt (netlist hash, model hash,
  certificate hash, verdict) that a separate binary re-checks; receipts are the
  evidence artefacts of section 7.

### 4.3 The chip contract (what each new chip supplies)

| Item | Ingot-4 example | Where it lives |
|---|---|---|
| **Block wiring** on `hnl-builder` | the six blocks: adder+ALU, register file+accumulator, PC, return stack, decoder, fetch/IR/HALTED; then the top-level core | `code/packages/rust/ingot4-netlist` (#21019, #20797) |
| **ISA step model**: a Warrant machine *and* the Rust `BvDomain` form of the same step | `ingot4-isa`; the interim Rust form is #20805, the Warrant machine is #21020 (single source of truth) | `code/packages/rust/ingot4-isa` |
| **Oracle adapters** for `cpu-lockstep` | wrappers for `intel4004-simulator`, `intel4004-gatelevel` and the netlist simulator, normalising to the PF46 trace tuple | `ingot4-netlist` tests or `ingot4-lockstep` |
| **Port and state map** | which netlist nets are `ui_in`, `uo_out`, `uio`; which flops are `ACC`, `CY`, `R0..R15`, `PC`, stack, `HALTED`, phase, IR | data in the chip package |
| **Abstraction function** | netlist state to ISA state (for Ingot-4: `PC` and the stack are read at the instruction boundary; the half-fetched IR is invisible) | chip package |
| **Invariants** | stack pointer in 0..2; phase = 1 implies IR holds a two-byte opcode; `HALTED` freezes `PC`; and so on | chip package, proved in #20804 |
| **Cycles-per-instruction function** | `1` for a one-byte instruction, `2` for a two-byte one (a function of the first byte) | chip package |
| **Golden corpus** | G1-G7 and U1-U3 of PF46 section 10.3: Nib sources, hex, expected final state | `code/specs/data/ingot4/golden/` |
| **Proofs program** | the binary that runs every block proof, the reset proof, the invariants and the whole-chip refinement, and prints/checks receipts | `code/programs/rust/ingot4-proofs` |
| **Tiny Tapeout package** | `tt_um_adhithyan15_ingot4`, `info.yaml`, cocotb test, docs | `code/programs/...` or a template repo (#21022) |

### 4.4 Cross-language data

Other language lanes (and the site) must not each re-implement a chip. They
consume **committed fixtures** that Rust binaries generate: a `gen` binary
writes the golden corpus, the netlist JSON and its hash, and the receipts;
a `check` binary fails in CI if the committed files drift from what the Rust
code and the compiler would produce today. Ports of the kit itself to other
languages are deferred (#21024); nothing new depends on the Python packages
`python/hardware-vm` (`HnlSimulator`) or `python/nibble4-netlist`, which are a
frozen earlier lane left untouched.

---

## 5. Warrant features Ingot needs (Rust-lane profile)

Ingot needs three things the Warrant language does not have yet:

1. **`Bits<N>`**: a fixed-width bit-vector type with wrapping arithmetic and
   slicing (#20810).
2. **`machine` and `refines`**: a state machine declaration (state, a step
   relation) and a claim that one machine refines another through an
   abstraction function and a cycles-per-instruction function (#20811).
3. **HNL binding**: a claim can name a netlist by SHA-256 and say "this
   netlist refines that machine" (#20812).

These ship as an **opt-in Rust-lane-only profile**. A document that uses them
declares the profile; every other Warrant lane (Python, TypeScript, Go, ...)
**rejects such a document with a clear diagnostic** ("this document uses the
`hardware` profile, which only the Rust lane implements") instead of silently
ignoring a claim it cannot check. This keeps the digest-equal cross-lane
guarantee of the existing Warrant corpus intact.

The normative text for item 1 (`Bits<N>`) and for the profile gate is
[VER04w](VER04w-warrant-bits.md).

---

## 6. Assumptions and evidence (proposals)

Everything in this section is a **proposal**. The catalogue is regenerated
later (#20808), and signing the catalogue or a bucket file is an **owner
action**.

### 6.1 Id grammar (checked against VER13 and the checker)

- **Assumption ids** match `[A-Za-z0-9._-]+` (the checker's `ID_RE`) and by
  convention are lowercase dotted `<layer>.<topic>.<name>`; the layer for
  netlist and clocking facts is `gate` (VER13 section 3.7).
- **Evidence ids** are `/`-separated, 1 to 16 segments of
  `[A-Za-z0-9_.:-]`, with the namespace first; a pattern `*` matches exactly one
  segment (`catalogue.rs`, `parse_pattern`). The existing `gate/...` patterns in
  `code/assumptions/evidence-kinds.json` have **four** segments
  (`gate/*/step-equivalence/*`, `gate/*/drat/*`, `gate/*/truth-table/*`,
  `gate/*/netlist/*`, `gate/*/port-cut/*`, `gate/*/step-differential/*`,
  `gate/*/structural/*`), so a per-chip id is `gate/<chip>/<kind>/<name>`. The
  three-segment examples in VER13 section 5 (`gate/rv32i/step-equivalence`) are
  illustrative and do not match the committed patterns; this spec follows the
  patterns.
- **Brick receipt ids** (amendment, ING05 section 2.2, slice K1b). A row of a
  *brick claim* has the id `gate/brick/<name>/<slug>/<obligation>` and its
  receipt has the chip token `brick`. The first segment is `gate`, the second
  is the fixed word `brick` (in the place of a chip name), `<name>` is the
  brick's lowercase kebab-case name, `<slug>` is the id-safe form of its
  canonical parameter string (ING05 section 2.3), and `<obligation>` is one or
  more segments (`miter`, `exhaustive`, `inv/base`, ...). That is **five or
  more segments** (at most 16, none empty, none `.` or `..`; a chip receipt may not hold a
  `gate/brick/` row), so it is *not* a four-segment per-chip id; the two families
  never overlap because `brick` is reserved as a chip token. These are receipt
  and hardware-manifest row ids, which `ca-assurance-report --check-hw-claims`
  reads as plain tokens: they are not matched against an evidence-kind pattern
  of `evidence-kinds.json`, so no row was added there (add one when a
  manifest that matches by pattern first carries brick ids).

### 6.2 The existing `gate.*` ids are RV32I-shaped

VER13 section 3.7 was written for the RV32I gate-level engine. One id is
**false** for Ingot-4:

- `gate.clocking.one-instruction-per-cycle` ("every instruction retires in
  exactly one clock step"). Ingot-4 spends **1 or 2 clocks per instruction**,
  chosen by the fetch-phase bit (PF46 section 6.1). So that id cannot be cited
  for Ingot-4, and the "step count equals cycle count" argument must be replaced.

Proposed replacement and additions (ids are proposals):

| Proposed id | Meaning | Discharged by |
|---|---|---|
| `gate.clocking.bounded-cycles-per-instruction` | Every instruction retires in a number of clocks given by a stated function of the first opcode byte, with a stated upper bound (Ingot-4: 1 or 2). Turns "step count" into "cycle count" through that function. | the variable-cycle refinement proof |
| `gate.memory.external-rom-combinational` | The program memory is **outside** the netlist and answers in the same clock as the address (PF46 section 7). The core's only data-dependent inputs from it are the instruction byte pins. | the port-cut proof plus a declared deployment statement |
| `gate.reset.all-state-flops-reset` | Every state flop has the documented reset value after reset (PF46 owner answer Q5: all 64 register flops reset). | the reset proof |

Ids kept unchanged for Ingot-4: `gate.model.is-netlist`,
`gate.primitives.correct`, `gate.sequential.ideal-dff`, `gate.isa-equivalence`
(its discharge is now the Ingot-4 step refinement).

### 6.3 Per-chip evidence artefact ids (proposals)

All four-segment, so they match the committed patterns where one exists:

| Proposed id | Kind (committed pattern) | Evidence |
|---|---|---|
| `gate/ingot4/netlist/core` | `netlist-extraction` (`gate/*/netlist/*`) | the core's netlist and its SHA-256 |
| `gate/ingot4/truth-table/alu`, `.../decoder` | `exhaustive-truth-table` | exhaustive enumeration of the block, `domain: full` |
| `gate/ingot4/drat/alu`, `.../decoder`, `.../pc`, ... | `drat-certificate` | one per block miter, certificate digest |
| `gate/ingot4/step-equivalence/core` | `one-step-miter` (`gate/*/step-equivalence/*`) | whole-chip step refinement against the ISA machine |
| `gate/ingot4/port-cut/rom` | `port-cut-proof` | the external-ROM cut |
| `gate/ingot4/step-differential/lockstep` | `step-function-differential-run` | the three-way lock-step run over the golden corpus (rung `tested`) |
| `gate/ingot4/structural/cpi` | `structural-netlist-proof` | the bounded cycles-per-instruction function |
| `gate/ingot4/reset/core` | **new kind**, proposed pattern `gate/*/reset/*` | the reset proof |
| `gate/ingot4/invariant/stack`, `.../regfile` | **new kind**, proposed pattern `gate/*/invariant/*` | inductive invariants |

The two new kinds need an entry each in `code/assumptions/evidence-kinds.json`
(no two patterns may match the same id; neither overlaps an existing one).

### 6.4 The published contract id

The issues call the published claim "`ingot4.isa.step`". VER29 section 3.1
fixes the shape of a functional contract id as
`contract.<package>.<claim>`, where `<package>` is a package directory name
(`[A-Za-z0-9][A-Za-z0-9_-]*`) and `<claim>` is a Warrant identifier. The
VER29-conformant spelling is therefore **`contract.ingot4-isa.step`**, with
`ingot4-isa` the Rust package holding the ISA machine (section 4.3). `ingot4.isa.step`
remains the informal name in issues and prose. A software proof (#21021) cites
the contract id; it never cites the netlist directly.

The id stays **open**, with the reason "impl is not the bound netlist", until
#20812 binds the netlist to the claim by digest: a `checked` `refines` row over
two Warrant machines is not a statement about any netlist
([VER04y](VER04y-warrant-machine-refines.md) 12.1).

---

## 7. Milestones

Tracking is in GitHub issues, not in this file; the list below is a map from
milestone to issues, so it does not carry status.

| Milestone | Meaning | Issues |
|---|---|---|
| **M1: Ingot-4 runs** | Nib program runs on the Ingot-4 netlist in Rust, three-way lock-step agrees on G1-G7 and U1-U3 | #20795 (this spec), #20796, #21016, #21017, #21018, #21019, #20797, #20807 |
| **M2: Ingot-4 checked** | Blocks exhaustive and SAT/DRAT with sabotage; reset proof; invariants; whole-chip refinement; evidence rows and catalogue ids | #20799, #20800, #20801, #20802, #20803, #20804, #20805, #20806, #20808 |
| **M3: HAL contract** | Warrant Rust-lane profile; ISA as a Warrant machine; netlist bound to it; the contract published; a first software consumer proves a golden Nib program per run | #20810, #20811, #20812, #21020, #20813, #21021 |
| **M4: Fab-ready** | Verilog writer, Verilator lint, Yosys equivalence vote; the Tiny Tapeout package (the submission itself is an owner action) | #20809, #21022 |
| **M5: GPU** | Ingot-G1 spec and build | #21023 |
| **M6: Ingot-8** | 8008 subset running Oct | #20815 |

Cross-cutting: LRAT certificates checked by the kernel, which is the road to
`proved` (#20814); porting the kit to other languages (#21024).

### 7.1 Distance to silicon (honest)

- Ingot-4 on an open shuttle: near (M1-M4). Payment and submission are owner
  actions, and Tiny Tapeout limits must be re-verified before committing
  (PF46 section 14.3).
- A `checked` RV32I fabricated through an external flow: a year or more.
- Fabrication through our own physical flow: not on a defensible horizon (our
  `asic-*` packages have no timing analysis, and placement and routing are
  teaching models).

---

## 8. Non-goals

- Not a vendor clone: no electrical, timing or pinout equivalence is claimed.
- No claim stronger than `checked` for hardware until the TCB items in section
  3.1 close.
- No new oracle semantics: when lock-step disagrees, the netlist or the
  compiler is fixed, never `intel4004-simulator` or `intel4004-gatelevel`.
- No timing closure, power or DRC/LVS claims: those belong to the external flow.
- No Python or other-language implementation of the kit in this phase.

---

## 9. Quality gates for every kit crate and chip

This section is a *static definition*. It says what "good enough" means and in
what order; it deliberately carries no status table. Status lives in GitHub
issues (epic #20816) and in each crate's README.

### 9.1 The ladder

Each gate sits on top of the previous ones. A kit crate or a chip is as strong
as the highest gate it has met *with all lower gates met*.

G-sec sits between G2 and G3: it needs the hostile-input corpus of G2, and everything above it assumes it. (The ids G1-G7 are unchanged; "G-sec" is the additional entry.)

| Gate | What it demands |
|---|---|
| **G1** | Unit tests with at least **95% line and branch coverage** (the bare minimum; the repository bar of 80% is a floor, not a target). |
| **G2** | **Fuzz and hostile-input tests** on every untrusted-input surface (netlist JSON, Verilog text, certificates, receipts, hex images), using the VER05 property and VER06 fuzz engines where they exist for the language, plus **property tests** for algebraic laws (for example: flatten then simulate equals simulate hierarchically). |
| **G-sec** | **Whole vulnerability classes shown impossible** (section 9.5): the weakness matrix of the crate's lane (VER15/VER15a) has no open row. Classes the language and analyzer exclude are machine-excluded; the rest are attacked with hostile inputs and bounded, with a rung label that never exceeds the evidence. |
| **G3** | **Integration tests across crates**: builder to flatten to simulator; simulator versus AIG (the same netlist, evaluated both ways, agrees); compiler to bytes to netlist. |
| **G4** | **Differential and lock-step** checking against **independent oracles**: `intel4004-simulator`, `intel4004-gatelevel`, later Verilator and Yosys. Independent means written separately, not a wrapper of the thing under test. |
| **G5** | **Exhaustive checking** (`domain: full`) wherever the input space allows. |
| **G6** | **SAT/DRAT-checked claims** (VER18) with **sabotage controls**: each proof must reject a deliberately broken design. Rung: `checked` (section 3.1). |
| **G7** | **Warrant-stated contracts** and VER29 linking: the claim is written in Warrant, bound to the artefact by hash, and published so that other layers can cite it. |

### 9.2 The release floors

On top of the ladder, every crate that is to be *released* meets the
VER31 section 5 floors F1-F12 (see
[VER31](VER31-tiered-release-standard.md)): F1 tests pass, F2 coverage at the
repository bar, F3 lint (`clippy -D warnings`), F4 a recorded security review,
F5 fuzz and property tests on every untrusted-input surface, F6 recorded
benchmarks, F7 README and CHANGELOG, **F8 zero third-party runtime
dependencies**, **F9 licence (`MIT` in the manifest plus a `LICENSE` file)**,
F10 a fresh generated assurance report, F11 version rules, F12 supply-chain
provenance. F8 shapes the kit: a kit crate may depend on other kit crates and
on the workspace's own libraries, not on third-party crates. F9 is why every
crate, chip and the Tiny Tapeout package carry the MIT licence (section 1
item 5).

### 9.3 Two design rules

**(a) Composable, independently publishable crates.** Each kit crate stands
alone: its own README, its own CHANGELOG, its own tests, a **narrow public
API**. Kit crates have **no cyclic dependencies** and **no chip-specific
dependencies**: `hw-proof` never imports `ingot4-netlist`; the chip depends on
the kit, never the reverse. A chip crate supplies data and wiring through the
interfaces of section 4.3.

**(b) Dependency injection and capabilities.** Kit libraries are **pure**.
Each has a `required_capabilities.json` that declares **no capabilities**, and
its code uses no filesystem, no environment variables, no wall clock and no
ambient randomness. Seeds, clocks and I/O are **injected by the caller** (a
function takes a seed or a reader; it never opens a file). Only thin *program*
crates (the `gen` and `check` binaries of section 4.4, and the proofs
programs) touch files, and they declare **narrow capabilities** through the
capability cage (`code/specs/13-capability-security.md`,
[D21](D21-capability-cage.md); crates `capability-cage` and
`required-capabilities-compiler`). `required-capabilities-compiler` generates
narrow operation boundaries from the manifest today; extending it to generate
narrow **filesystem boundaries for our programs** (a `gen` binary may write only
under its fixture directory) is an extension and is **pending**.

### 9.4 Pending gates are recorded, never skipped

A gate that is not met yet is recorded as **pending** in two places: the crate
README's "Quality gates" section and the tracking issue. It is **never silently
skipped** and never described as met. Throughput is preferred: land an
increment with its pending gates documented, then update the README and the
issue when the gate is met. A crate's README "Quality gates" section lists G1-G7, G-sec (with its weakness matrix)
and the floors, each as *met* (with the number or command that shows it) or
*pending* (with the issue).

### 9.5 G-sec: whole vulnerability classes shown impossible

The owner's requirement, in his words: *Warrant requires you to prove that all
classes of CVEs are not possible. We need to attack our own software with
hostile inputs and prove that classes of issues are not possible.* This gate
uses the machinery that already exists; it invents no new scheme.

**The rule (VER00 section 8.2, VER15, VER15a).** The weakness registry
(`code/specs/data/weakness-registry-v2.json`, 29 CWE classes) lists every
class relevant to code this repository writes; the Rust lane's threat list is
`code/specs/data/weakness-registry-v2/lanes/rust.json`. Every shipped package's
assurance report carries a **weakness matrix**, one row per class, and each row
is closed one of two ways: **excluded by construction** (machine-checked) or
**applicable and discharged** (attack corpus, targeted fuzzing and a proof).
**Any open row blocks release.** VER00 section 7.4.1 adds that **bounds**
(`steps <= f(n)`, `heap <= f(n)`, `depth <= k`, `output <= f(n)`) are *required*
for every operation that takes hostile input; they discharge CWE-400/770,
409, 674, 1333 and 407.

**Per-crate mechanics**, exactly as `rust/logic-gates`, `ct-compare`, `gf256`
and `arithmetic` already do (see `code/packages/rust/logic-gates/BUILD`):

- `#![forbid(unsafe_code)]` in the crate.
- `required_capabilities.json`, **empty** for every pure kit crate.
- The capability analyzer in `BUILD`:
  `cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .`,
  then `--check-module`, then `--verify-cert effect_certificate.json` (with
  `--emit-cert` to write the certificate). This **machine-excludes** the
  memory-safety classes (CWE-416, 787, 125, 415, 476) and the capability
  classes (CWE-78, 89, 22, 79, 117, 362, 367).
- `assurance-profile.json`, and `assurance_report.json` produced and checked
  by `coding_adventures_ca_assurance_report --check`, which carries the
  weakness matrix.

**Applicable classes for the kit.** The kit parses untrusted netlist JSON and
builds and simulates hostile netlists, so these rows are *applicable* and need
attack evidence:

| Class | Hostile input | Evidence required |
|---|---|---|
| CWE-20 input validation | malformed or inconsistent netlists | a **rejection corpus at every position** (every field, every index) |
| CWE-502 malformed deserialization | arbitrary bytes as netlist JSON, receipts, certificates | fuzz (VER06 engine where it exists) |
| CWE-400 / CWE-770 memory exhaustion | huge net, cell or bus counts | hard size limits, with attack tests that hit each limit |
| CWE-674 recursion depth | deeply nested hierarchy, long combinational chains | a depth limit, or iteration instead of recursion |
| CWE-407 algorithmic complexity | adversarial netlists that blow up flatten, settle or AIG lowering | a work budget with a typed error when exceeded |
| CWE-190 / CWE-704 width arithmetic | widths and indexes at the type boundary, narrowing casts | checked arithmetic plus boundary rows |
| panic-freedom | every untrusted input | no input panics: the same corpora assert an error value, never a panic |

**Honest status.** The full assurance report needs a Warrant document for the
crate (the Warrant "W-track"). Until it exists, a crate records, in its README
"Quality gates" section and in its tracking issue:

1. which weakness rows are **machine-excluded now** (the analyzer output);
2. which rows are **attacked and tested**, labelled `tested` or `bounded`, never
   `proved`;
3. which proofs are **pending**, with what closes them (W1/W2, a `steps` or
   `heap` bound proof under VER00 section 7.4.1).

A pending row is never described as closed. Each crate's gate table has a
**weakness matrix** entry, valued *pass* (every row closed, report checked) or
*pending* (with the list above).

**Attack tests for every row (owner clarification, 2026-12-07).** The owner's
words: *it might be impossible to prove everything, but we should at least add
tests to see what happens.* So, normatively:

- **Every row of a crate's weakness matrix names at least one attack test** that
  *runs the attack* and *asserts the observed outcome*. This holds for **every
  row status**: excluded by construction, not applicable, applicable and
  discharged, and pending proof.
- **A row is never closed by an argument alone.** "The analyzer excludes it" or
  "the language cannot do that" is evidence for the status; it is not a
  substitute for a test that tries the attack.
- Behaviour that is **surprising but not a bug** is pinned by a test whose name
  starts with `OBSERVED:` (for example `OBSERVED: a 4-deep call overwrites the
  oldest return address`) and is **listed in the crate README**, so a later
  change to it is a visible decision.
- The matrix has **four columns**:

  | Column | Content |
  |---|---|
  | class | the CWE id and name from the registry |
  | status | `excluded`, `not-applicable`, `discharged` or `pending` |
  | attack test | the test (file and name) that runs the attack and asserts the outcome |
  | what closes it | for `pending`, the proof or bound that would close it (W1/W2, a `steps`/`heap` bound); otherwise the evidence already in hand |

- A **blank attack-test cell needs a one-line reason** why no attack can be
  expressed against this crate (for example, "no allocation API exists to
  attack"). A blank without a reason fails the gate.
- Tests reach the rung **`tested`**, or **`bounded`** when they hit a stated
  limit. **Only proofs reach higher rungs.** A passing attack test never
  upgrades a row to `proved`.
