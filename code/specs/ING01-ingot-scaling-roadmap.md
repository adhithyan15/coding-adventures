# ING01 - Scaling Ingot: validated bricks from the 4004 trajectory upward

**Status:** Draft for owner review. Planning only: no code changes with this
document.
**Depends on (read first):** [ING00](ING00-ingot-cpu-family.md) (the family,
the chip kit, the quality gates), [PF46](PF46-ingot-4-cpu.md) (Ingot-4),
[VER18](VER18-hardware-proofs.md), [LANG106](LANG106-retire-compiler-ir-route.md)
(IIR is the one compiler route), [OCT00](OCT00-oct-language.md) and
[OCT01](OCT01-intel-8008-backend.md) (Oct and its 8008 backend),
[SIR27](SIR27-c-to-semantic-ir.md) (C to Semantic IR).
**Tracking:** GitHub issues (epic #20816, gate board #21027). This document says
*what* and *why*. It carries no status table; each milestone below becomes an
issue when it is started.
**Proposed changes to ING00:** section 2 keeps ING00's ladder (owner decision
2026-12-12) and adds a microcontroller branch; section 9 lists every point where this
document differs from ING00. Until the owner accepts them, ING00 wins.

---

## 0. The one-paragraph version

Ingot-4 proved that the kit works: a chip is *data plus wiring* on top of
crates that are written once. The next step is to make that true at every
scale. We follow the order in which real CPUs met their problems (4004, 8008,
8080, 8086, then the 32-bit ideas: protection, pipelining, caches, paging,
superscalar, out-of-order), but each problem is solved **once**, as a
**brick**: a parametric netlist builder, a reference model, a proof template
and a sabotage control, released and gated on its own. A chip is then a short
list of bricks, a decode table and a golden corpus. The same bricks build a
**microcontroller branch** (core plus on-chip memory, GPIO, timers, UART,
interrupts) and the **GPU branch**. Alongside the hardware, every chip gets an
**IIR backend**, so any language that compiles to IIR (Nib, Oct, Twig, BASIC,
ALGOL, Lisp, Python and the rest, plus C and Rust once their IIR frontends
exist) can run on any chip big enough to host it, and is refused with a
precise reason otherwise. C is spelled out as the guiding case: a static
subset ("C0") on Ingot-8, real C on the 8080-class chip, freestanding C on the
32-bit chips. Every compiled program is checked three ways: the host IIR VM,
the ISA simulator and the chip's netlist in lock-step.

```
                 hardware ladder (section 2)            IIR languages it can host (section 6.4)
  1971  Ingot-4   4-bit, ROM only            <-------   tier S that fits: Nib
  1972  Ingot-8   8-bit, RAM, I/O ports      <-------   tier S: Oct, Brainfuck, C0
        Ingot-8M  microcontroller branch     <-------   tier S + HAL headers
  1974  Ingot-80  16-bit address, SP, IRQs   <-------   tier R: C1, ALGOL, BASIC, Rust subset
  1980  Ingot-51M Harvard MCU, peripherals   <-------   tier R + HAL
  1978  Ingot-86  16-bit, microcode, queue   <-------   tier R; tier D (Twig, Lisp, Python...) becomes practical
  1985  Ingot-A32 ARM1-class, first pipeline <-------   tiers S, R, D; freestanding C
  1986  Ingot-R32 MIPS-class, 5 stages       <-------   tiers S, R, D
  2011+ Ingot-V32 RV32: caches, MMU,         <-------   everything, then an OS
                  superscalar, OoO, RV64
        Ingot-G   GPU branch (ING00 2.1)     <-------   shader DSL
```

---

## 1. Principles

1. **A brick is the unit of reuse and of evidence.** Nothing is validated
   "inside a chip" that could be validated once as a brick. A chip's own proof
   obligations shrink to its decode table, its control, its wiring and the
   whole-chip refinement.
2. **One new idea per rung, as in ING00.** Each rung adds *at most* one new
   architectural idea and one new verification technique. If a rung needs two,
   split it.
3. **Follow history for the order of ideas.** The order in which CPUs met
   their problems is a good teaching order and a good dependency order (you
   cannot pipeline what you cannot sequence). The ISA for each rung is the one
   where its idea first appeared most clearly: the Intel line up to 16 bits,
   then ARM1, MIPS and RISC-V (section 2.2).
4. **Historical ISA subsets buy oracles.** The repository already has Rust
   behavioural and gate-level simulators for the 4004, 8008, 8080, 8085, 8051,
   Z80, 8086, ARM1, MIPS R2000 and RISC-V, and IIR backends for all of them. Choosing a
   compatible subset gives every rung *independent* oracles for lock-step (gate
   G4) and a compiler backend that already exists. That is the strongest reason
   to stay ISA-compatible.
5. **Proofs must scale with width.** Exhaustive checking stops at about 8-bit
   operands. Above that, bricks are verified by *slice composition* (section
   4.3): exhaust a small slice, then prove the composition by SAT. A brick that
   has no width-scaling story is not done.
6. **Same standards as ING00 section 9**, at every rung and for every brick:
   Rust only (Python frozen), MIT, G1 (95% line and branch) through G7, G-sec
   weakness matrix, zero third-party runtime dependencies, empty
   `required_capabilities.json` for libraries, narrow capabilities for `gen`
   and `check` programs, input limits sized to need with a measured worst case
   of about 2 s and 256 MB per run (owner decision 2026-12-07).

   **How the envelope is enforced (2026-12-22, issues #22493 and #22497).**
   The 2 s is a sizing target. It is measured on reference hardware and
   reported in the crate README and in the worst-case example's output, but a
   test does not pass or fail on it. A shared CI runner measures its own load:
   the `hnl-aig` ceiling symbol view failed 11 of 18 scheduled runs, and the
   `hnl-bricks-mem` shapes 6 of 13. Those failures happened under a
   wall-clock bar and again under a ratio to a floor timed in the same test,
   and neither crate had regressed. A hostile-resource test asserts two
   things instead:
   - **Work as counts** (VER00 section 7.4.1, `steps <= f(n)` as a concrete
     inequality). The counts come from a meter the caller injects, or from
     the library's own deterministic ledgers plus the allocations the run
     makes. Two examples: name bytes read and key comparisons in `hnl-aig`'s
     symbol view; and, for `hnl-bricks-mem`'s worst-case shapes,
     `hnl-builder`'s flat-work and storage ledgers with the allocation count
     and the bytes allocated. The bound is derived from the algorithm where
     there is one, or else is a per-shape budget. Its constant comes from
     measured counts plus a small margin that is written down. The test
     also runs a negative control, such as a quadratic sort, a sort on the
     whole key, or the same design built twice, and shows that it breaks the
     bound. A count is the same on every machine and every run. Where the
     counted units cannot see a kind of regression (a loop that slows down
     without allocating, in a library that has no meter yet), the test's
     documentation says so.
   - **Heap as bytes**, from a counting allocator or the process `VmHWM`, as
     before.

   Elapsed seconds stay in the output as information. A library never reads
   the clock to report its work. The meter is a parameter, and production
   callers pass one that compiles to nothing.

---

## 2. The ladder, revised

### 2.1 Rungs

Each row is one future chip spec. "Historical anchor" is the chip whose
problem we are re-solving, not a product we copy (ING00 section 1 naming rules
still apply: products are `Ingot-<n>`, never a vendor name).

| Rung | Chip | Historical anchor | The new architectural idea | The new verification technique |
|---|---|---|---|---|
| 1 | **Ingot-4** | 4004 (1971) | A CPU at all | Stuttering refinement, inductive invariants, the whole proof stack (ING00) |
| 2 | **Ingot-8** | 8008 (1972) | **RAM and I/O on a multiplexed bus**, multi-cycle control, flags | Memory as a **cut port** with a RAM contract; refinement with a variable, data-independent CPI (section 3) |
| 2M | **Ingot-8M** | (the 8048 idea, 1976) | **Microcontroller**: core plus on-chip SRAM, GPIO, timer, UART | Peripheral contracts as Warrant machines; composition of core and peripheral proofs (section 5) |
| 3 | **Ingot-80** | 8080 / 8085 (1974-76) | **16-bit address, stack in memory, interrupts** | Bounded model checking and **k-induction**; precise interrupt entry |
| 3M | **Ingot-51M** | 8051 (1980) | **Harvard MCU** with bit addressing, interrupt priority, timers, UART | Interrupt priority and nesting as a proof obligation; peripheral reuse proof |
| 4 | **Ingot-86** | 8086 (1978) | **16-bit datapath, microcode, prefetch queue** (the BIU/EU split is the first decoupled front end) | **Microcode** as a proof obligation; queue refinement under flush |
| 5 | **Ingot-A32** | ARM1 (1985) | **32-bit load/store machine** with the **first pipeline** (3 stages: fetch, decode, execute), barrel shifter, conditional execution | **Refinement under flush** |
| 6 | **Ingot-R32** | MIPS R2000 (1986) | **5-stage pipeline** with forwarding, stalls, load and branch delay slots | **Burch-Dill** flushing refinement |
| 7 | **Ingot-V32** | RV32I (2011 onward) | **A complete modern ISA**, cleanly specified | The whole ISA as a Warrant machine; compliance suites as extra votes |
| 8 | **Ingot-V32C** | 486 (1989) | **RV32IM, pipelined, with on-chip caches** (I and D) and a multiplier; a memory system with wait states | Cache transparency (the cached system refines the uncached one); multiplier verification; timing kept in the VER13 `uarch.*` layer |
| 9 | **Ingot-V32S** | 386 (1985) | **Privilege, traps and paging** (Sv32 MMU, TLB, page walker) | Precise exceptions; address translation as a proof obligation |
| 10 | **Ingot-V32X** | Pentium (1993) | **Superscalar**: dual in-order issue, branch prediction | Issue-pair commutation; predictor proved not to affect architectural state |
| 11 | **Ingot-V32O** | Pentium Pro (1995) | **Out-of-order**: renaming, reservation stations, reorder buffer | ROB-flush refinement (in the McMillan / Hosabettu style) |
| 12 | **Ingot-V64** | (2005 onward) | **RV64 with an MMU (Sv39), then multicore** with cache coherence | Coherence protocol model checking (MSI, then MESI) |

Rungs 5 onward are a direction, not a schedule (as in ING00). Each rung starts
only when the one below is `checked` and its contract is published. Rungs 1-12
keep ING00's ladder (owner decision 2026-12-12, section 2.2) and spell out its
last rungs: ING00's rung 8 (RV32IM, pipeline, caches) and rung 9 (RV64 with an
MMU) are split so that each new idea gets its own rung. Note that the 386's
ideas (rung 9) come *after* the 486's (rung 8) here: privilege and paging need
precise exceptions, and precise exceptions are much easier to explain and prove
once there is a pipeline to flush. History did them in the other order;
dependency order wins.

### 2.2 Why three 32-bit ISAs (owner decision 2026-12-12)

Rungs 1-4 follow the Intel line. At 32 bits the family follows ING00: an
ARM1-class chip, a MIPS-class chip, then RISC-V for every later lesson. The
owner chose this over two alternatives: a 386-class x86 chip (exact history,
but variable-length decode and a micro-op layer before any pipeline) and
switching straight to RV32I (fewer ISAs, but the ARM1 and MIPS lessons folded
into one rung). What the choice buys and costs:

- **Each ISA is the clearest home for its lesson.** ARM1 is the first
  commercial RISC pipeline and small enough to prove whole; MIPS was designed
  around the classic 5-stage pipeline, with its hazards visible in the ISA
  (delay slots); RISC-V is the cleanest modern specification to carry
  privilege, caches and out-of-order execution.
- **Every rung keeps independent oracles.** The repository has Rust
  behavioural and gate-level simulators and IIR backends for all three
  (`arm1-simulator`, `arm1-gatelevel`, `arm1-backend`; `mips-r2000-*`;
  `riscv-simulator`, `riscv-gatelevel`, `riscv-backend`), so lock-step (G4) and
  C compilation work at every rung.
- **Cost:** three Warrant ISA machines and three `isa-table`s instead of one.
  The bricks (section 4) are what keeps this affordable: the 32-bit datapath,
  barrel shifter, regfile, pipeline registers and hazard unit are shared; only
  decode tables, ISA machines and control differ.

### 2.3 The GPU branch

Unchanged from ING00 section 2.1 (Ingot-G1, beam-racing shader array), with
one addition: Ingot-G1 is built **only from bricks** (section 4) plus a
mask unit and a VGA timing brick, and its follow-on (an SIMT compute core with
external RAM, "Ingot-G2") reuses the Ingot-8 bus interface and, later, the
rung-7 cache bricks. Section 4.5 lists which bricks each branch takes.

The GPU branch's source language is **Heddle**, specified in
[HED00](HED00-heddle.md). Its level 0 targets Ingot-G1; its higher levels state
requirements for later chips and do not change the plan above.

---

## 3. Ingot-8 in detail

This is the next chip, so it is specified most concretely. It is now its own
spec, [ING07](ING07-ingot-8.md) (ING04 and ING05 reserve ING06 for the Level 2 bus
adapter, so the "next free PF number" became ING07); this section is the input to
that spec, not a replacement for it. ING07 amends section 3.2 below: all 193
oracle-defined opcodes are implemented, undefined opcodes fault (a fourth outcome
beside implement, `NOP` and `HLT`), and the "parity with Route A" prerequisite is
replaced by acceptance against each program's source-level expected result.

### 3.1 Goal and done-when

- **Goal:** an 8-bit CPU that executes the 8008 instructions the Oct compiler
  (and later the C0 subset, section 6) actually emits, with external RAM and
  I/O ports, built entirely from kit bricks, with every block `exhaustive` or
  `checked` and the whole chip `checked` against a Warrant ISA machine.
- **Done when (issue #20815):** Oct golden programs run three ways in
  lock-step (Ingot-8 netlist, `intel8008-simulator`, `intel8008-gatelevel`);
  the block proofs are checked with sabotage controls; the whole-chip
  refinement and reset proofs are checked; the contract
  `contract.ingot8-isa.step` is published.

### 3.2 The ISA subset: measured, not guessed

As for Ingot-4 (PF46 section 3.2), the subset is **measured from compiler
output**, never chosen from the datasheet. One wrinkle must be fixed first:

- The full Oct-to-8008 path today is Route A (`oct-ir-compiler` to
  `ir-to-intel-8008-compiler`), which LANG106 retires in Rust. The Route B
  backend `intel8008-backend` is a minimal-viable port (`const_*` and `ret_*`
  only).
- **Prerequisite I8-M0:** bring `oct-iir-compiler` plus `intel8008-backend` to
  parity with Route A on the Oct corpus (this is LANG106 migration work that
  Ingot-8 needs anyway). The opcode histogram is then taken from Route B
  output, over the Oct golden corpus plus the C0 corpus once it exists.

Expected shape (to be replaced by the measurement): `MOV r,r`, `MVI`,
`MOV r,M` and `MOV M,r` (memory through H:L), the eight ALU groups (`ADD`,
`ADC`, `SUB`, `SBB`, `ANA`, `XRA`, `ORA`, `CMP`) in register, memory and
immediate forms, `INR`/`DCR`, the four rotates, `JMP`/`CALL`/`RET` and their
flag-conditional forms, `IN`/`OUT`, `HLT`. Instructions the compiler never
emits are a decision per opcode, recorded in the chip spec exactly as PF46
section 4.3 does: implement (if cheap and needed for hand-written tests),
decode as a defined `NOP`, or decode as `HLT`. The 8008's start-up interrupt
is deferred to Ingot-80.

### 3.3 Architectural state

| State | Width | Notes |
|---|---|---|
| `A`, `B`, `C`, `D`, `E`, `H`, `L` | 7 x 8 bits | `H:L` is also the 14-bit memory pointer (`M`) |
| Flags `CY`, `Z`, `S`, `P` | 4 bits | Parity is even parity of the result |
| `PC` | 14 bits | 16 KiB address space |
| Return stack | 7 x 14 bits | The 8008 keeps `PC` in an 8-entry on-chip stack; 7 levels of nesting. Overflow wraps silently (as on the 8008); the chip spec states it |
| `HALTED` | 1 bit | |
| Microarchitectural | about 20 bits | bus state, IR (up to 3 bytes), cycle counter; invisible to the ISA machine |

Roughly 230 state flops, against about 130 for Ingot-4. The stack is the
biggest single item (98 flops); section 3.8 discusses shrinking it.

### 3.4 Memory and I/O: the multiplexed bus brick

Ingot-4 had a ROM that answered in the same clock. Ingot-8 needs reads *and
writes*, a 14-bit address and 8-bit data, through Tiny Tapeout's fixed
24-pin interface (8 in, 8 out, 8 bidirectional). Historically the 8008 met the
same pin problem with a **multiplexed 8-bit bus** run in states: T1 sends the
low address byte, T2 sends the high address bits plus a 2-bit cycle type
(instruction fetch, memory read, memory write, I/O command), T3 transfers data.
Ingot-8 does the same, with our own timing:

```
 clock state:   T1              T2                       T3
 uo_out[7:0]    addr[7:0]       {type[1:0], addr[13:8]}  (status / debug)
 uio[7:0]       (hi-Z)          (hi-Z)                   data in (read) or data out (write)
 ui_in          (control: READY, INT later, TEST, debug select)
```

This is the first **interface brick**, `bus-mux8` (section 4.2): a small state
machine with a stated *protocol contract* (what the core may assume about the
external memory, what it guarantees on each state). It is reused by Ingot-8M,
Ingot-80 (16-bit address: T1 low, T2 high) and Ingot-G2. A `READY` input adds
wait states (T3 repeats while `READY` is low); this is also where the
external-memory assumption becomes a **cut-port contract**:

- `gate.memory.external-ram-contract` (proposed assumption id): a read in T3
  returns the value of the last write to the same address, or the loaded image
  if none. The proof never sees the memory, only this contract; the deployment
  (demo board, FPGA block RAM) states that it meets it.
- The FPGA profile wraps the same core around block RAM, exactly as PF46
  section 7.2 does for Ingot-4's ROM, and states that the wrapper is outside
  the "only our gates" claim.

I/O instructions use the same bus with the I/O cycle type: `IN p` drives the
port number as the address byte and reads data in T3; `OUT p` drives it and
writes `A`. The 8 input and 24 output ports are therefore *off-chip* on
Ingot-8 and *on-chip peripherals* on Ingot-8M (section 5).

### 3.5 Microarchitecture: multi-cycle, table-driven

```
                 +-------------------- control sequencer (brick: seq-fsm) ----------+
                 |  state = (bus state T1..T3, cycle number 1..3, phase)           |
                 |  next   = f(decode lines, READY)                                  |
                 +----------------------------------------------------------------+
                        ^ decode lines                       | enables, selects
   IR (1-3 bytes) --> decoder (brick: decode-pla, generated from the ISA table)
                                                             v
  regfile 7x8 (2R1W) ---> ALU 8-bit (brick: alu-slice x2) ---> flags unit (Z,S,P tree, CY)
       ^   H:L ---> address mux ---> bus-mux8 <--- PC 14-bit (brick: counter) <--- stack 7x14
       +--------------------------- result mux <-------------- data-in latch
```

- **One instruction = 1 to 3 bus cycles**, each of 3 clocks (more with wait
  states). The cycles-per-instruction function is a function of the first
  opcode byte and the `READY` input history, so it is **data-independent**:
  this is the generalisation of Ingot-4's 1-or-2 clock rule and the reason for
  the new refinement form in section 3.7.
- **No pipeline and no microcode.** The sequencer is a hardwired state machine
  generated from the same ISA table as the decoder (section 4.4). Microcode is
  saved for Ingot-86, where it is the point of the rung.
- **The ALU is two 4-bit slices.** The Ingot-4 adder and logic become the
  `alu-slice` brick (a 4-bit slice with carry in, carry out, generate and
  propagate, in the tradition of the 74181 and Am2901). Ingot-8 instantiates
  two; Ingot-86 four; the 32-bit chips eight with a lookahead unit. This is the
  first payoff of bricks: the 4-bit work is reused, not redone.

### 3.6 Bricks used by Ingot-8

| Brick (section 4) | Status | Ingot-8 instance |
|---|---|---|
| `full_adder`, `ripple_adder`, `incrementer`, `decrementer`, `mux_tree`, `decoder`, `register`, `regfile`, `up_counter`, `stack` | exist in `hnl-builder::datapath` | regfile 7x8 2R1W; PC 14-bit; stack 7x14; INR/DCR |
| `alu-slice` | new: extracted from the Ingot-4 ALU | 2 slices, ops ADD/ADC/SUB/SBB/AND/XOR/OR/CMP |
| `rotate-unit` | new, tiny | RLC/RRC/RAL/RAR |
| `flags-unit` | new: zero detect (exists), parity tree, sign | Z, S, P, CY |
| `bus-mux8` | new | 14-bit address, 2-bit cycle type, READY |
| `seq-fsm` | new: a generic multi-cycle sequencer generated from a state table | 3 bus states x 3 cycles |
| `decode-pla` | new: decoder generated from the ISA table | 256-entry opcode decode |
| `isa-table` | new (toolchain brick, section 4.4) | the 8008 subset as data |

### 3.7 Verification plan

| Level | What | Rung reached |
|---|---|---|
| Bricks | Every brick instance either cites its brick claim at those parameters (section 4.3) or re-runs it; the ALU (2^20 input combinations per op group with carry), flags unit, rotate unit and decoder (every opcode, every sequencer state) are **exhaustive** (`domain: full`); regfile, stack, bus and sequencer are SAT miters with DRAT | `exhaustive` / `checked` |
| Sabotage | Each block proof ships a mutant it must reject (`hw-proof::mutate`), and the counterexample replays on the simulator | (control) |
| Reset | Every state flop reaches its documented value | `checked` |
| Invariants | Sequencer state is legal; IR length agrees with the opcode; stack pointer in range; `HALTED` freezes `PC` and the bus | `checked` (k-induction if plain induction is too weak; this would pull ING00's rung-3 technique forward, which is fine) |
| Whole chip | The netlist with memory **cut** refines the Warrant ISA machine `ingot8-isa`, with memory modelled as an array under the RAM contract; one ISA step = the CPI function's number of bus cycles | `checked` |
| Lock-step | Three-way: netlist sim, `intel8008-simulator`, `intel8008-gatelevel`, over the Oct golden corpus, per-instruction directed tests, and a **constrained-random instruction stream** generated from the ISA table (only implemented opcodes, legal operands) | `tested` |
| Fuzz | Hostile HNL, hostile hex images, hostile corpus files, random memory contents and random `READY` patterns (the core must never wedge: a liveness bound on bus cycles per instruction) | G2 |

The proposed evidence ids follow ING00 section 6.3 with `ingot8` in place of
`ingot4`, plus one new kind: `gate/ingot8/port-cut/ram` (pattern
`gate/*/port-cut/*` already exists) and `gate/ingot8/protocol/bus` (new kind,
proposed pattern `gate/*/protocol/*`) for the bus protocol contract.

### 3.8 Size and silicon

- **Estimate:** about 230 flops plus 2 ALU slices, a 7x8 regfile read
  structure and a 256-way decode: likely 3-5 Tiny Tapeout tiles. As in PF46
  section 7.2 this must be replaced by a Yosys `stat` number, and Tiny Tapeout
  limits must be re-verified against current documentation before committing.
- **Shrinking options, if needed:** a parameter for stack depth (the chip spec
  records the depth Oct and C0 actually use, measured by the compiler, and the
  ISA machine models the wrap at that depth), or moving the stack to external
  RAM (which would break 8008 compatibility, so it is not preferred).
- **FPGA profile:** same core, block RAM wrapper, a UART bootloader added later
  by Ingot-8M.

### 3.9 Milestones

| Milestone | Meaning |
|---|---|
| **I8-M0** | Oct through Route B (`oct-iir-compiler` + `intel8008-backend`) at parity with Route A; opcode histogram measured; Ingot-8 chip spec written and merged |
| **I8-M1** | New bricks (`alu-slice`, `rotate-unit`, `flags-unit`, `bus-mux8`, `seq-fsm`, `decode-pla`, `isa-table`) each at G1-G3 with brick claims (section 4.3) |
| **I8-M2** | `ingot8-netlist` blocks and top level; `ingot8-oracles` adapters; lock-step agrees on the golden corpus and the random stream |
| **I8-M3** | Ingot-8 `checked`: block proofs, reset, invariants, whole-chip refinement with the RAM cut, sabotage controls |
| **I8-M4** | Warrant `ingot8-isa` machine; `contract.ingot8-isa.step` published; first software consumer (an Oct golden program proved per run) |
| **I8-M5** | Verilog, Verilator lint, Yosys equivalence vote; Tiny Tapeout package with a demo-board memory responder (submission is an owner action) |

---

## 4. Bricks

### 4.1 What a brick is

A brick is a parametric hardware building block that ships **everything needed
to trust it**, so that a chip can cite it instead of re-proving it:

| Part | What it is |
|---|---|
| **Builder** | An `hnl-builder` function with three forms, as `datapath` already does: inline, module, instance. Parameters are explicit (width, depth, ports) |
| **Reference model** | The same behaviour written once against `hw-proof`'s `BvDomain`, so it runs concretely (exhaustive checks, replay) and as an AIG (SAT) |
| **Contract** | The brick's interface promises in prose and in Warrant: what it assumes of its inputs, what it guarantees, which input combinations are *defined but unused* (as Ingot-4's reserved ALU codes are) |
| **Proof template** | A function `prove(params) -> Receipt`: exhaustive when the domain is small, SAT/DRAT otherwise, plus slice composition for wide instances (4.3) |
| **Sabotage set** | Mutants the template must reject, with counterexample replay |
| **Brick claim** | The receipt, keyed by `(brick name, version, parameters, netlist hash)`; a chip cites it by that key, and a `check` binary re-verifies |
| **Gates** | Its own README with a quality-gates section, CHANGELOG, G1-G3 tests, G-sec matrix row set |

A brick lives in a kit crate, never in a chip crate (ING00 section 9.3 rule a:
the chip depends on the kit, never the reverse). Small bricks stay in
`hnl-builder::datapath`; families of bricks with their own proofs get their own
crates (for example `hnl-bricks-arith`, `hnl-bricks-bus`). Splitting
`datapath` out of `hnl-builder` is a decision for the first brick PR.

### 4.2 The catalogue, by layer and by the rung that first needs it

Existing crates that are behavioural models today (`cpu-cache`,
`cpu-pipeline`, `branch-predictor`, the historical simulators) are **reference
oracles** for the bricks, not bricks themselves.

**Combinational bricks**

| Brick | First rung | Notes |
|---|---|---|
| adders: ripple (exists), carry-lookahead, parallel prefix (Kogge-Stone or Brent-Kung) | 1 / 5 | Lookahead is where the 32-bit lesson on carry delay lives |
| `alu-slice` (4-bit, G/P outputs) and `alu-lookahead` | 2 / 5 | The Ingot-4 ALU, generalised |
| `rotate-unit`, then `barrel-shifter` | 2 / 4 | Barrel shifter: log-depth mux layers |
| `flags-unit` (zero, sign, parity, overflow, aux carry) | 2 / 3 | Overflow and aux carry arrive with 8080/8086 |
| `bcd-adjust` (DAA) | 3 | |
| `multiplier`: iterative (shift-add), then array, then Booth radix-4 | 4 / 8 / 10 | **Risk:** SAT is notoriously weak on multiplier equivalence; see 4.3 |
| `divider`: iterative restoring, then non-restoring | 4 | |
| `priority-encoder`, `comparator`, `mux_tree` (exists), `decoder` (exists) | 1-3 | |
| `decode-pla` (generated from `isa-table`) | 2 | Replaces hand-written decoders from Ingot-8 on |

**Sequential bricks**

| Brick | First rung | Notes |
|---|---|---|
| `register`, `regfile` N-read M-write (exist), `up_counter` (exists), `stack` (exists) | 1 | Regfile gains bypass options at rung 5-6 |
| `seq-fsm`: generic multi-cycle sequencer from a state table | 2 | |
| `fifo` (parameter depth, width) | 4 | The 8086 prefetch queue; later UART buffers, store buffers |
| `shift-register` (serial in/out) | 2M | UART, SPI |
| `microcode-seq`: micro-PC, micro-ROM interface, branch on condition | 4 | |
| `sram-port`: an on-chip memory **cut** with a stated read/write contract | 2M | On silicon the macro is outside our gates; the contract is what we prove against |

**Interface bricks**

| Brick | First rung | Notes |
|---|---|---|
| `bus-mux8` (multiplexed address/data, cycle type, READY) | 2 | Section 3.4 |
| `bus-sync` (valid/ready handshake, separate address and data) | 5 | The internal bus of the 32-bit chips |
| `mmio-decoder`, `port-decoder` | 2M | Address ranges to peripheral selects, proved disjoint and total |
| `irq-controller`: single line, then vectored with priority and masking | 3 / 3M | |
| `bus-arbiter` (round robin, fixed priority) | 8 | Instruction and data caches sharing one memory |
| `cache`: direct-mapped, then set-associative; write-through, then write-back | 8 | `cpu-cache` is its oracle |
| `tlb` and `page-walker` | 9 | |
| `coherence-node` (MSI, MESI) | 12 | |

**Pipeline and speculation bricks**

| Brick | First rung | Notes |
|---|---|---|
| `pipe-reg` (stage register with stall and flush) | 5 | `cpu-pipeline` is its oracle |
| `hazard-unit`, `forward-mux` | 6 | |
| `branch-predictor`: static, then 2-bit counters, then BTB | 6 / 10 | `branch-predictor` crate is its oracle; proved to affect timing only |
| `issue-pair` (dual issue checker) | 10 | |
| `rename-table`, `free-list`, `rob`, `reservation-station` | 11 | |

**Peripheral bricks** (section 5)

`gpio`, `timer` (prescaler, compare, overflow), `uart` (8N1, then FIFO),
`spi` (master), `watchdog`, `vga-timing` (ING00 section 2.1).

**Verification bricks** (kit crates, not netlists)

| Brick | First rung | Notes |
|---|---|---|
| `cpu-lockstep` oracle adapters (exists) | 1 | One adapter per historical simulator |
| `ram-model` and `port-model` for cut ports | 2 | Used by the simulator, lock-step and the refinement proof |
| `isa-stream-gen`: constrained-random instruction streams from `isa-table` | 2 | Stimulus for lock-step and fuzzing |
| protocol monitors: a checker per interface brick, usable in simulation and as a proof property | 2 | |
| `k-induction` in `hw-proof` | 2 or 3 | ING00 places it at rung 3; Ingot-8's sequencer may need it earlier |
| refinement under flush (rung 5), then Burch-Dill (rung 6) in `hw-proof` | 5 / 6 | |

### 4.3 How brick proofs scale with width

| Width class | Technique | Rung label |
|---|---|---|
| Inputs up to about 2^24 combinations | Exhaustive enumeration, `domain: full` | `exhaustive` |
| Adders, logic, shifters, muxes up to 64 bits | SAT miter against the `BvDomain` model, DRAT certificate checked by `drat-check` | `checked` |
| Sliced bricks (ALU, wide adders) | **Slice composition:** prove the 4-bit slice exhaustively including G/P and carry; prove by SAT that N slices plus the lookahead unit equal the N-bit model. The SAT problem is small because the slice is already trusted; the claim records both receipts | `checked` |
| Multipliers and dividers | SAT alone does not scale (a known weakness of CDCL on multipliers). Plan: exhaustive up to 8x8; above that, a structural proof that the array is the sum of partial products, plus SAT on each adder row, or an algebraic method added to `hw-proof` later. Until then a wide multiplier stops at `bounded(N)` and says so | `exhaustive` / `bounded(N)` |
| Memories, caches, TLBs | Prove one line or entry exhaustively; prove the array by a parametric (symmetry) argument stated as an assumption, or by SAT at a small instance plus an inductive invariant | `checked` at the instances proved |

A brick claim at width W is *not* a claim at width 2W; each instance a chip
uses is either covered by a receipt at exactly those parameters or re-proved
by the chip's proofs program. This is cheap (seconds per brick) and avoids a
parametric-proof claim we cannot check.

### 4.4 The ISA table: one source for decoder, assembler, generator and backend profile

Every rung needs the same five views of its instruction set: the hardware
decoder, the assembler and disassembler, the random instruction generator, the
ISA machine's decode, and the compiler backend's allowed-instruction profile.
Today each is written by hand, per architecture, and they can drift. The
proposal is one data brick, `isa-table` (a Rust crate holding a format and a
validator; each chip supplies its table as data):

```
 isa-table (per chip, data)            generated / checked from it
 ---------------------------           ------------------------------------------------
 mnemonic, encoding pattern,   --->    decode-pla netlist         (hardware)
 operand fields, length,       --->    sequencer state table      (hardware, multi-cycle rungs)
 cycle class, flags affected,  --->    assembler profile check    (the chip subset of an existing assembler)
 implemented? yes/nop/halt     --->    isa-stream-gen stimulus    (verification)
                               --->    backend subset profile     (compiler, section 6.5)
                               --->    opcode coverage report     (which table rows the corpus exercised)
```

The table does **not** replace the ISA step semantics (the Warrant machine is
still the single source of truth for behaviour, ING00 section 4.3); it holds
the encoding and the classification. A `check` test proves that the Warrant
machine and the table agree on lengths and on which opcodes are implemented.
For Ingot-4 the table can be written retroactively and checked against the
existing hand-written decoder: a cheap first test of the idea.

### 4.5 Which bricks each design takes

| Brick group | 4 | 8 | 8M | 80 | 51M | 86 | A32, R32, V32.. | G1 | G2 |
|---|---|---|---|---|---|---|---|---|---|
| adders, ALU slice, flags | x | x | x | x | x | x | x (lookahead) | x | x |
| regfile, counter, stack | x | x | x | x | x | x | x | x (per lane) | x |
| decode-pla + isa-table | (retro) | x | x | x | x | x | x | x | x |
| seq-fsm | | x | x | x | x | | (multi-cycle only) | | |
| bus-mux8 | | x | x | x | | | | | x |
| sram-port, mmio/port decoder, peripherals | | | x | | x | | (S: devices) | | |
| irq-controller | | | (polled) | x | x (priority) | x | x | | |
| fifo, microcode-seq, mult/div | | | | | (mul/div) | x | x (M ext) | | |
| pipeline, cache, MMU, speculation | | | | | | | rung by rung | | x (cache) |
| vga-timing, mask unit | | | | | | | | x | |

---

## 5. The microcontroller branch

A microcontroller is a CPU core plus on-chip memory plus peripherals plus
interrupts, sold as one part. With bricks this branch is mostly *assembly*:
the core is an existing rung, and every peripheral is a brick with its own
contract.

### 5.1 Ingot-8M (after Ingot-8)

```
            +-------------------- Ingot-8M ---------------------+
  ui_in --> | GPIO in  |                                         |
  uo_out <- | GPIO out |  Ingot-8 core --port bus--> port-decoder |
  uio <---> | UART tx/rx, SPI   timer   watchdog   sram-port 256B |
            |               boot ROM (tiny loader) or external ROM |
            +----------------------------------------------------+
```

- **Peripherals sit on the 8008 port space.** `IN p` and `OUT p` already exist
  in the ISA, so GPIO, timer and UART registers are ports, and Oct's `in()` and
  `out()` intrinsics (OCT00) reach them with no compiler change. This is why
  the first MCU sits on Ingot-8 and not later.
- **No interrupts yet:** peripherals are polled (a timer has an overflow flag
  that software reads). This keeps the core proof unchanged.
- **Memory:** a small on-chip SRAM through `sram-port` for data and stack-free
  locals; code from external memory over the same bus, or a tiny boot ROM that
  loads code over the UART into SRAM (the classic MCU bootloader lesson).
- **New proofs:** each peripheral refines a Warrant machine (a timer is a
  counter machine with a compare; a UART is a shift-register machine with a
  baud divider); the port decoder is proved total and disjoint; the whole MCU
  refines "ISA machine plus peripheral machines composed on the port bus",
  which is the first **composition** proof in the family.
- **Oracle gap:** there is no historical simulator for our peripherals. The
  independent oracle is a separately written behavioural Rust model of each
  peripheral (G4 requires it to be written separately, not wrap the netlist).
- **Silicon:** the most demo-friendly Tiny Tapeout candidate after Ingot-4:
  blink, read a button, print over UART.

### 5.2 Ingot-51M (after Ingot-80)

An 8051-compatible subset: Harvard memory, register banks, bit-addressable
memory, two timers, a UART, and five interrupt sources with two priority
levels. It reuses Ingot-8M's peripherals unchanged (that reuse is itself a
checked claim: the same brick claims are cited) and Ingot-80's interrupt
machinery, extended with priority. Oracles: `intel8051-simulator` and
`intel8051-gatelevel`; backend: `intel8051-backend`. It is the natural home for
the **HAL with proofs**: a C header set whose register map is *generated* from
the peripheral contracts, so a HAL function's precondition cites the
peripheral's Warrant contract.

### 5.3 Later MCU rungs

An RV32 microcontroller (the Ingot-V32 core plus the same peripherals, memory-mapped
through `mmio-decoder` and `bus-sync`) is the long-term target for "C runs on
our own MCU" with a standard toolchain shape. It needs no new peripheral work,
only a new bus adapter, which is the test of whether the bricks really are
reusable.

---

## 6. The toolchain ladder: any IIR language on any Ingot chip

### 6.1 The goal

The Nib-on-Ingot-4 instance of this section (the narrow-width frontend mode, `ingot-legalize` v0, the module emitter in `intel4004-backend`, the `ingot4-backend` image gate, and the statics decision) is specified in [ING02](ING02-nib-iir-ingot4.md). The other historical backends (Nib subset matrix, priority order, slices H0-H13) are in [ING03](ING03-nib-on-historical-backends.md).

Every Ingot chip gets an **IIR backend**, so that a program in *any* language
that compiles to IIR (Route B, LANG106) can be compiled for *any* Ingot chip
that can host it, and is refused with a precise diagnostic when it cannot. No
language is special: Nib and Oct are simply the first frontends that fit the
smallest chips.

Frontends that emit IIR in Rust today include Nib, Oct, Twig, Dartmouth BASIC,
ALGOL, Brainfuck, McCarthy Lisp, Python, Ruby, JavaScript, Perl, COBOL,
FLOW-MATIC and the computer-algebra languages (`*-iir-compiler` crates). Two
more are planned rather than present: **C** through `c-to-semantic-ir` and the
planned `semantic-ir-to-iir` bridge (LANG-PLATFORM-VISION), and **Rust**,
which today has a confined-subset frontend to WIR for verification (VER25a,
VER25b) but no IIR frontend yet; a Rust-subset-to-IIR frontend is a candidate
work item.

```
 Nib, Oct, Twig, BASIC, ALGOL, Lisp, Brainfuck,        LANG83 op check         Ingot backends
 Python, Ruby, JS, Perl, COBOL, ...  --*-iir-compiler--+                      +--> ingot4-backend
 C     --c-to-semantic-ir --semantic-ir-to-iir (planned)+--> IIR --> lang-aot -+--> ingot8-backend
 Rust  --rust-subset frontend (candidate)--------------+   (+ ingot-legalize)  +--> ingot80-backend ...
                                                                               +--> ingotV32-backend
     each Ingot backend = ISA family backend (instruction selection, encoding)
                        + Ingot profile (isa-table) + chip ABI and memory map + chip runtime
     then: image --> profile check --> lock-step (IIR VM, ISA simulator, netlist simulator)
```

### 6.2 What an Ingot backend is

An Ingot backend is a thin crate per chip (`ingot4-backend`, `ingot8-backend`,
...) that implements the `jit-core` / `aot-core` `Backend` trait and the LANG83
`op_support` declaration, and is registered in `lang-aot` as a target named
after the chip. It does **not** re-implement instruction selection: it wraps
the existing backend for its ISA family (`intel4004-backend`,
`intel8008-backend`, `intel8080-backend`, `intel8051-backend`,
`intel8086-backend`, `arm1-backend`, `mips-r2000-backend`, `riscv-backend`)
and adds what is specific to the chip:

| Part | What it is |
|---|---|
| **Profile** | The implemented instruction subset, generated from the chip's `isa-table` (4.4); enforced by the image check in 6.5 |
| **ABI and memory map** | Where code, data, stack and ports live on *this* chip (Ingot-4: ROM only, 16 nibble registers; Ingot-8: 16 KiB unified RAM, port map of Ingot-8M; and so on) |
| **Resource limits** | Call depth (Ingot-4: 3, Ingot-8: 7), register and RAM budget; a program that exceeds them is refused at compile time, never truncated (OCT00 principle 2) |
| **`op_support`** | Which LANG83 registry operations the chip can lower, honestly: an operation that needs a heap on a chip without one is refused with a reason |
| **Runtime** | Helper routines the chip needs (multiply, divide, wide arithmetic, later an allocator), shipped as part of the backend and covered by its tests |

Where the ISA family backend is incomplete (the 8008 one covers only `const_*`
and `ret_*` today), the work goes **into the family backend**, so the
historical-simulator targets gain from it too; the Ingot backend stays thin.

### 6.3 Shared lowering for small machines: `ingot-legalize`

Most IIR programs assume more than a 4- or 8-bit machine has. One shared set
of IIR-to-IIR passes, written once and used by every narrow backend (Ingot and
historical alike), closes the gap:

- **Width legalisation:** `u16`, `u32` and `i64` operations become chains of
  native-width operations with carry and borrow (the `adc`/`sbb` lesson of
  OCT00, done by the compiler).
- **Helper calls:** multiply, divide, modulo and variable shifts become calls
  into the chip runtime when the ISA lacks them.
- **Static frames:** on a chip with no addressable stack (Ingot-4, Ingot-8)
  every local gets a fixed RAM slot, after a check that the call graph is
  acyclic; recursion is refused with the cycle named.
- **Constant pools and strings** placed in ROM or RAM per the chip's memory
  map.

Each pass is a brick in the software sense: its own crate, tests, a
refinement claim where possible (the legalised program computes the same
values as the original on the IIR VM), and fuzzing with random IIR programs.

### 6.4 Which languages each chip can host

Not every language fits every chip, and pretending otherwise would break the
"no silently-ignored constraints" rule. Languages fall into three hosting
tiers by what their IIR needs from the machine:

| Tier | Needs | Languages (examples) | First chips that can host it |
|---|---|---|---|
| **S: static** | Fixed-width integers, no recursion, no heap | Nib, Oct, Brainfuck (needs tape RAM), C0 | Ingot-4 (Nib only: no RAM), Ingot-8, Ingot-8M |
| **R: stack** | Recursion, a stack in memory, pointers, small fixed-size data | C1, ALGOL, BASIC (with a small string heap), a Rust subset | Ingot-80, Ingot-51M and up |
| **D: dynamic** | Tagged values, a heap and a garbage collector (the `lang-runtime-core` model) | Twig, Lisp, Python, Ruby, JavaScript, Perl | Possible on Ingot-80 with 64 KiB for tiny programs; practical from Ingot-86, comfortable on the 32-bit chips |

Tier D needs a **target runtime**: the value representation, allocator and
collector running *on the chip*. The proposal is to write it once in a Tier R
language that already compiles through the same backends (C1 or the Rust
subset), so the platform hosts its own runtime instead of each backend
hand-writing one. This is the largest single piece of toolchain work in this
document and should get its own spec when Ingot-80 is reached.

The LANG83 `op_support` check plus the resource limits decide acceptance per
program, so a small Python program that uses only integers may well run on a
chip that cannot host Python in general; the diagnostic always names the
operation or limit that failed.

### 6.5 The Ingot profile check

A backend profile is a **hard gate**, not advice: if a backend emits an
instruction the target chip does not implement, compilation fails with a
diagnostic naming the instruction and the IIR operation that produced it. The
check runs on the encoded image, by decoding it against `isa-table`, so it
cannot be bypassed by a code path in the backend that forgets the profile.
This turns ING00's "measured subset" into a permanent contract between
compiler and chip: the chip implements everything the compiler emits, and the
compiler emits nothing else. With many languages feeding one chip, the
measured subset is the union over *all* accepted corpora, and a new language
that needs a new instruction is a recorded chip change, not a silent one.

### 6.6 C, one rung at a time

C is the language the owner named, so its stages are spelled out. It is one
instance of the tiers above.

| Stage | Target | What C it accepts | Why this is the limit |
|---|---|---|---|
| **C0** | Ingot-8, Ingot-8M | The SIR27 integer core: `uint8_t`, `uint16_t` (as pairs), globals and static arrays in RAM, functions with **static frames** (no recursion; the compiler rejects call cycles), `if`/`while`/`for`/`switch`, port intrinsics through a header (`__in(p)`, `__out(p, v)`). Freestanding: no libc, no heap | The 8008 has no addressable stack, so automatic storage must be static; this is how early 8-bit C subsets worked |
| **C1** | Ingot-80, Ingot-51M | A real stack in memory: recursion, pointers (16-bit), `int` is 16 bits, structs, a small runtime (multiply, divide, shifts as helpers), `crt0`, a linker map, interrupt handlers through an attribute, HAL headers | The 8080's SP makes C calling conventions ordinary (as Small-C did historically) |
| **C2** | Ingot-86 | Near pointers in one segment, 16-bit `int`, hardware multiply and divide | Segmentation beyond one segment is out of scope |
| **C3** | Ingot-A32, Ingot-R32, Ingot-V32 and later | Freestanding C; a libc subset in the repository; then the HOS work (historical OS simulator) as the first operating system on Ingot-V32S | Standard 32-bit targets; the same C corpus runs on all three ISAs, which is itself a differential check of the three backends |

Each stage needs, in order: the SIR-to-IIR bridge for the constructs it
accepts; family-backend coverage of the IIR operations those constructs lower
to; `ingot-legalize` where the chip is narrow; the profile check; a corpus.

### 6.7 How the toolchain is validated

- **Three-way differential per program, any language:** run the IIR module
  (a) on the host IIR VM (`vm-core`, the reference for every Route B
  language), (b) on the ISA simulator from the Ingot backend's image, (c) on
  the Ingot netlist simulator from the same image. (b) and (c) must agree
  instruction by instruction (lock-step); (a) and (b) must agree on outputs.
  A disagreement between (a) and (b) is a compiler bug; between (b) and (c) a
  chip bug.
- **Cross-chip differential:** the same IIR module, accepted by several Ingot
  backends, must produce the same output on every one of them. This catches
  legalisation and ABI bugs that a single target hides.
- **Random programs:** a generator of well-defined IIR modules driven by the
  LANG83 operation registry (every op, every width, edge values), plus a
  generator of well-defined C0/C1 programs (in the spirit of Csmith, written
  in Rust as a repository crate), feed both differentials. This is the
  toolchain's G2.
- **Per-language corpora:** each language's existing conformance corpus is
  run against every chip that accepts it; refusals are recorded and must name
  a reason, so the hosting table in 6.4 is generated from evidence, not
  written by hand.
- **Hostile input:** the frontends and the image decoder already have fuzz
  obligations; the profile check adds one more surface (a hostile image).
- **Per-run proofs:** ING00's M3 software consumer (a golden program proved
  per run against the published chip contract) extends to every language once
  the chip's contract exists, because the proof is about the image, not the
  source language.

### 6.8 Backend milestones

| Milestone | Meaning |
|---|---|
| **B-M1** | `ingot4-backend`: wraps `intel4004-backend` with the Ingot-4 profile and limits; Nib through Route B runs on the Ingot-4 netlist in three-way differential; other Tier S programs that fit are accepted, the rest refused with reasons |
| **B-M2** | `ingot-legalize` passes (width, helpers, static frames) with IIR-VM refinement tests and random-IIR fuzzing |
| **B-M3** | `ingot8-backend` (needs I8-M0's family-backend work); Oct, Brainfuck and C0 run on Ingot-8 |
| **B-M4** | `ingot80-backend`; C1, ALGOL, BASIC, the Rust subset (if its frontend exists) |
| **B-M5** | Tier D target runtime spec and first dynamic language (Twig or Lisp) on a chip |
| **B-M6** | Backends for every later rung as each chip lands; the hosting table regenerated each time |

---

## 7. Cross-cutting needs

| Need | Why | When |
|---|---|---|
| `k-induction` and BMC in `hw-proof` | Multi-cycle sequencers and interrupts | Ingot-8 or Ingot-80 |
| Memory abstraction in refinement | RAM is outside the netlist from Ingot-8 on | Ingot-8 |
| Composition of proofs (core + peripherals, core + cache) | Microcontrollers and memory systems | Ingot-8M |
| Simulator speed | Ingot-V32C with caches runs many cycles; `hardware-vm::hnl` has 64-way lanes; a compiled-simulation backend may be needed, and its result must be differential-tested against the interpreter | Rung 5-8 |
| HNL scale limits | ING00 limits are sized to 10x the planned chip (100k cells); a pipelined chip with caches may exceed that. Limits grow per rung, each time with a re-measured worst case under the ~2 s / 256 MB target | Rung 5-7 |
| FPGA as the main platform from Ingot-86 up | Tiny Tapeout tile budgets fit rungs 1-3 (perhaps 4); larger rungs run on FPGA through `hnl-verilog` and `real-fpga-export` | Rung 4 |
| LRAT checked by the kernel | The only road to `proved` (ING00 section 3.1) | Independent |

---

## 8. Order of work

The order below keeps every step small, gated and useful on its own.

1. **Finish Ingot-4 M1-M4** (ING00). Nothing here starts a new chip before
   Ingot-4 is `checked`; brick extraction can start now because it only
   refactors.
2. **Brick extraction from Ingot-4** (no new behaviour): `alu-slice` from the
   Ingot-4 ALU, the brick-claim receipt format, the retroactive Ingot-4
   `isa-table` checked against its decoder. Ingot-4 must keep its proofs green
   through the refactor: that is the first evidence that bricks are a safe
   unit.
3. **I8-M0** (Oct through Route B, measured subset) in parallel with step 2;
   this is compiler work and needs no hardware.
4. **I8-M1 to I8-M5** (section 3.9).
5. **Backends in parallel with chips:** B-M1 (`ingot4-backend`) can start
   now; B-M2 (`ingot-legalize`) next; then **Ingot-8M**, B-M3 and **C0** in
   parallel (they share the corpus and the port intrinsics).
6. **Ingot-80**, **C1**, then **Ingot-51M** with the HAL.
7. **Ingot-86**, then the 32-bit rungs in order: Ingot-A32, Ingot-R32,
   Ingot-V32 and up.
8. **Ingot-G1** whenever bricks for it exist (after step 4 it needs only the
   mask unit and `vga-timing`).

---

## 9. Differences from ING00 (proposals, need owner acceptance)

1. ING00 section 2's ladder is kept (owner decision 2026-12-12). Its rung 4
   is fixed as the 8086-class chip, and its rungs 8-9 are split into rungs 8-12
   here (caches, privilege and paging, superscalar, out-of-order, RV64 and
   multicore), one idea per rung.
2. New microcontroller branch (Ingot-8M, Ingot-51M) beside the CPU ladder and
   the GPU branch.
3. `k-induction` may be needed at Ingot-8 rather than rung 3.
4. New kit concepts: the brick contract and brick claims (4.1), `isa-table`
   (4.4), one IIR backend per chip with shared `ingot-legalize` passes and
   language hosting tiers (6.2-6.4), the backend profile check (6.5).
5. New proposed assumption id `gate.memory.external-ram-contract` and evidence
   kind `gate/*/protocol/*`.

---

## 10. Owner questions

| # | Question | Recommendation |
|---|---|---|
| Q1 | ~~At 32 bits, Intel line, RV32I, or ING00's ARM1/MIPS/RV ladder?~~ | **Decided 2026-12-12: keep ING00's ladder** (section 2.2) |
| Q2 | First microcontroller on Ingot-8 (port-mapped peripherals, polled) or wait for Ingot-80 (interrupts)? | Ingot-8M on Ingot-8: it reuses the 8008 port space and gives an early demo |
| Q3 | Ingot-8 stack depth: full 7 levels (8008-compatible) or a depth parameter sized to measured compiler use? | Full 7 unless the Yosys estimate forces a cut |
| Q4 | Where do bricks live: grow `hnl-builder::datapath`, or separate `hnl-bricks-*` crates? | Separate crates for brick families that carry proofs; keep tiny helpers in `datapath` |

---

## 11. Non-goals

- No new compiler route: Ingot backends are thin Route B backends that wrap
  the existing ISA family backends; no frontend is written for Ingot alone.
- No vendor clones: compatibility is at the ISA level only (ING00 section 8).
- No claim above `checked` for hardware; no claim above `bounded(N)` for wide
  multipliers until a scalable method exists.
- No schedule for rungs 5 and up.
- No Python or other-language ports of the kit in this phase.
