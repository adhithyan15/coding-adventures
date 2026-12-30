# PF46 - Ingot-4: our own 4-bit CPU, from NAND to Nib to silicon

**Status:** Owner answers recorded 2026-12-07 (section 16); revised 2026-12-07.
Spec only. Backlog tracking lives in GitHub issues (epic #20816), not in this file.
**Parent:** PF00 portfolio refresh, section S9 and Appendix C; family spec
`ING00-ingot-cpu-family.md` (the ladder, the chip kit and the chip contract).
**Name:** "Ingot-4" (renamed from the working name "Nibble-4" on 2026-12-07;
decided by the owner, section 16 Q1). Licence: MIT.
**Implementation language:** Rust. The Python packages `python/hardware-vm`
(`HnlSimulator`) and `python/nibble4-netlist` are a frozen earlier lane; they
keep their names, are not extended, and are superseded by the Rust kit
described in ING00 (see section 15).
**Depends on (read first):** 07d (behavioural 4004), 07d2 (gate-level 4004),
NIB00/NIB01 (Nib language and its 4004 backend), `gate-netlist-format`, `hdl-ir`,
`hardware-vm`, `synthesis`, `tech-mapping`, `real-fpga-export`,
`standard-cell-library`, `sky130-pdk`.

---

## 0. The one-paragraph version

We already have every ingredient of a computer except the last link in the
chain: logic gates, adders, an ALU, a gate-level 4004 *simulator*, a compiler
from the Nib language to 4004 machine code, and a chain of hardware tools (HDL
IR, netlists, tech mapping, an FPGA exporter). What we do **not** have is a
CPU that exists as a *netlist* - a wiring list of gates and flip-flops that a
tool could turn into an FPGA bitstream or a chip layout. Ingot-4 is that
CPU: a from-scratch design that executes a small, exactly-measured subset of
the 4004 instruction set, assembled only from our own gate recipes, simulated
gate by gate by our own simulator, running programs that our own Nib compiler
produced, and (as stretch goals) running on an FPGA and fabricated through
Tiny Tapeout. The story we want to be able to tell is:

```
 NAND gate  ->  adder  ->  ALU  ->  Ingot-4 netlist  ->  Nib program runs
   (ours)       (ours)    (ours)        (ours)              (ours)
```

This document is the specification. It contains no implementation. Its job is
to pin down *what* we are building, *which* instructions it must run (taken
from evidence, not from memory), *where* the program memory lives, *how* we
will prove it correct, and *what is missing* on the road (section 11, which
is now mostly a record of work that has landed).

---

## 1. Goals and non-goals

### Goals

1. **G1 - A real netlist CPU.** Ingot-4 exists as an HNL netlist
   (`gate-netlist-format`) built only from the cell set that format defines
   (`AND2`, `OR2`, `NOT`, `XOR2`, `MUX2`, `DFF_R`, ...), generated
   programmatically from our existing gate recipes (section 9).
2. **G2 - Exactly the instructions Nib needs.** The ISA subset is *measured*
   from the Nib compiler's output (section 4), not guessed. Adding an opcode
   needs evidence that the compiler or a golden program uses it.
3. **G3 - Three-way agreement.** For every golden program, the behavioural
   simulator, our netlist executing on a netlist simulator, and the existing
   `intel4004-gatelevel` simulator produce identical per-instruction traces
   (section 10).
4. **G4 - A teachable artefact.** Every block is explained the way the rest of
   this repo is: truth tables, diagrams, an analogy, then the wiring.
5. **G5 - A path to hardware.** An FPGA build through the open toolchain
   (section 13) and a Tiny Tapeout submission package (section 14). Both are
   *paths*, not promises: the owner decides whether to spend money and time.

### Non-goals

- **Not a 4004 clone.** We do not reproduce the Intel 4004's transistor
  design, timing, pinout, or its MCS-4 chip family (4001 ROM, 4002 RAM, 4003
  shifter). We do not claim electrical or cycle-level equivalence.
- **Not the full 46-instruction set.** Opcodes nothing in our stack emits
  (BCD adjust, ISZ, RAM status, ROM port ops, ...) are out of v1 (section 4.3).
- **No data RAM in v1.** The Nib backend can emit RAM instructions but the
  front end never reaches them today (section 3.2). RAM is an explicit later
  profile.
- **No interrupts, no I/O instruction set, no self-modifying code.**
- **No new simulator semantics.** When the three runs disagree, we fix the
  *netlist* (or the compiler), never the oracle simulators (PF00 rule).
- **No timing closure claims.** Static timing, power and DRC/LVS are done by
  the real external flow (OpenLane/LibreLane via Tiny Tapeout), not by our
  educational `asic-*` packages.

---

## 2. Naming and IP note

- **Product name.** "Ingot-4" is the final name (owner decision, 2026-12-07;
  previously the working name "Nibble-4"). It is the first rung of the Ingot
  family (ING00). The name was chosen so the project does not borrow anyone's
  trademark; a trademark check on "Ingot" is still an **owner action** before
  any public page, `info.yaml` or tape-out metadata uses it. Module prefix:
  `ingot4_` (e.g. `ingot4_core`, `tt_um_adhithyan15_ingot4`). The product page
  (`code/sites/products/data/nibble-4.product`) still carries the old name and
  is refreshed by a separate chore.
- **Never** call the product "Intel 4004", "i4004" or "MCS-4", and do not use
  Intel logos or die imagery. Saying that Ingot-4 "executes a 4004-compatible
  instruction subset" (an ISA-compatibility statement) is accurate and fine.
- The design is original: we write our own netlist builders from our own gate
  library and use the *public instruction-set description* only as a
  behavioural contract. We do not copy any layout or schematic.
- A quick legal check of the naming/wording is recommended before publishing a
  product page or submitting to a shuttle (owner action, section 14.3).
- **Licence: MIT** for everything, including the hardware sources and the Tiny
  Tapeout package (owner decision, 2026-12-07; it replaces the earlier
  Apache-2.0 default). Tiny Tapeout requires an open-source licence on the
  submitted design.

---

## 3. What the survey found (evidence base)

All statements below were verified against the repository on 2026-11-30 with
Python 3.12 (the Nib toolchain needs PEP 695 syntax, so `python3` older than
3.12 fails; record as a quirk).

### 3.1 The existing bricks

| Brick | Where | State |
|---|---|---|
| Gates, flip-flops, `register()` | `logic-gates` (20+ lanes) | Mature, *functions*, not netlists |
| Adders, 4-bit ALU | `arithmetic` (`ALU`, `ALUOp`) | Mature |
| Behavioural 4004 | `intel4004-simulator` | Mature; the *oracle* |
| Gate-level 4004 | `intel4004-gatelevel` (py, go, rust, ts, perl) | Mature, simulation-only |
| Assembler / packager | `intel-4004-assembler`, `intel-4004-packager` | Mature |
| Nib compiler | `nib-compiler` -> `nib-ir-compiler` -> `ir-to-intel-4004-compiler` | Works, with defects (3.2) |
| HNL data model | `gate-netlist-format` (JSON; cells incl. `DFF`, `DFF_R`, `MUX2`) | Defined; no simulator |
| HIR + simulator | `hdl-ir`, `hardware-vm` | `assign` only (section 11) |
| Synthesis | `synthesis` | Combinational only |
| Tech mapping | `tech-mapping` (maps `DFF` -> `dfxtp_1`, `DFF_R` -> `dfrtp_1`) | Table exists |
| FPGA export | `real-fpga-export` (HIR -> Verilog, yosys/nextpnr driver) | No HNL -> Verilog |

### 3.2 What the Nib compiler really emits

Method: compiled every Nib program found in the Nib packages' tests, READMEs
and the NIB00/NIB01 specs (167 candidate snippets, 95 compile end-to-end) plus
targeted probes, and collected the mnemonics in the generated assembly
(`CompileResult.assembly`).

**Observed mnemonic set (14, historical survey of 2026-11-30; re-measured below):** `LDM`, `LD`, `XCH`, `ADD`, `SUB`, `IAC`, `CMA`,
`TCS`, `FIM`, `JCN`, `JUN`, `JMS`, `BBL`, `HLT`.

Observed `JCN` condition codes: `0x4` (jump if ACC == 0) and `0xC` (jump if
ACC != 0) only.

Reachable in the *backend source* but **never produced from Nib source today**:
`SRC`, `RDM`, `WRM` (the `LOAD_BYTE`/`STORE_BYTE` lowering; Nib `static`
variables currently fall back to registers) and `NOP`. The backend also emits
the mnemonic `AND` for the `&` operator, which is **not a 4004 instruction**:
the assembler rejects it (`Unknown mnemonic: 'AND'`), so a program using `&`
fails at the assemble stage.

**Re-measured 2026-12-07, after PF-046i landed (Rust `nib-compiler`).** The
backend changed under the fixes (section 3.3), so the set above is the
*historical* survey. Compiling the control-flow, arithmetic and bitwise
constructs again and collecting the mnemonics gives:

- Plain programs (`+%`, `if`/`else` with `== != < <= > >=`, `for`, calls,
  `u8` literals): `LDM LD XCH ADD SUB IAC CMA CLC CMC TCC FIM JCN JUN JMS BBL
  HLT` (16). Three differences from the old set: **`CLC`** now precedes every
  `ADD` and `SUB` (the stale-carry fix), **`CMC`** and **`TCC`** now implement
  the comparison tails, and **`TCS` is no longer emitted** (the old `TCS`
  lowering was the loop bug).
- The bitwise `&` operator (and `&&`, which lowers through it) is now
  implemented as a rotate-and-add sequence that adds **`CLB`, `RAL`, `RAR`**
  (plus `TCC`, `ADD`, `CLC`). It no longer emits the non-instruction `AND`.
- Still unsupported by the Rust Nib compiler (compile-time error, not silent
  miscompilation): `|`, `^`, `*`, `<<`, `>>`, `+?`, `while`.

These changes are why section 4 grew (section 4.3). Nothing here changes the
*method*: the subset follows the compiler, and a rung that the compiler stops
using is demoted to a free rider rather than silently dropped.

`HLT` (byte `0x01`) is not a real 4004 opcode; it is a repository-wide
simulator convention (07d) that the Nib `_start` stub ends with. Ingot-4
implements it (section 4.2).

### 3.3 Toolchain defects found while surveying (now fixed: PF-046i)

These mattered because Ingot-4 must be *faithful to the oracles*, and a CPU
that runs programs "identically" to the oracles will also run them
identically *wrong*. They were logged here as prerequisite work (PF-046i) and
were never to be "fixed" inside the CPU. **PF-046i is done**: the Nib backend
fixes landed in every language lane (PRs #20601, #20602, #20604, #20605,
#20608, #20612, #20614, #20616, #20628). The original findings, kept for the
record, and their resolution as measured on 2026-12-07 with the Rust
`nib-compiler` and `intel4004-simulator`:

1. **ADD without carry clear.** `ADD` computes `ACC + Rn + carry`, so a carry
   left from an earlier overflow leaked into the next addition (`15 +% 1`
   followed by `2 +% 3` left `6`). *Fixed:* the backend emits `CLC` before
   every `ADD` and `SUB`. This is why `CLC` is in the core set (section 4.3).
2. **`for` loops never terminated.** `CMP_LT` was lowered to `SUB; TCS`, and
   `TCS` yields `9 + carry`, never zero. *Fixed:* the comparison tail is now
   `CLC; ...; SUB; CMC; TCC` and loops halt (G6 and G7 below run to `HLT`).
3. **`==` had inverted polarity.** `if 3 == 3` took the else arm. *Fixed:*
   G5 now takes the then arm (section 10.3). The old G5 expectation encoded
   the wrong arm and is **stale**; section 10.3 records the corrected state.
4. **Silently empty constructs** (`while`, `|`, `*`, `!=`, `>`). `!=` and `>`
   now compile to real code; `while`, `|`, `^`, `*`, shifts and `+?` are now
   rejected with a clear compile error instead of producing an empty body. Do
   not build a golden program on them.

Consequence: the golden programs in section 10.3 include loops and
comparisons and G6/G7 are **required**. One observation worth keeping honest:
the two `u8` lets of G4 are both placed in register pair `P1` by the current
backend (the second `FIM` overwrites the first), so G4 distinguishes the
oracles from the netlist only on the final pair value. That is the toolchain's
behaviour, recorded as measured; it is not an Ingot-4 concern.

---

## 4. The ISA subset

### 4.1 Instruction formats

The 4004 uses 8-bit opcodes, some followed by an 8-bit operand byte.
Notation: `R` = 4-bit register number, `P` = register pair number (pair `P`
= registers `R(2P)` and `R(2P+1)`; `FIM` encodes the *even* register number in
its low nibble), `N` = 4-bit immediate, `C` = 4-bit JCN condition,
`A` = address bits.

```
 1-byte:  [ opcode hi | operand lo ]            e.g.  LD R3  = 1010 0011 = 0xA3
 2-byte:  [ opcode hi | field lo ] [ byte 2 ]   e.g.  JUN 0x123 = 0100 0001 | 0010 0011
```

### 4.2 The subset (v1 core: exactly what Nib emits)

(Rows 1-14 are the original 2026-11-30 measurement. Rows 15-17 were added on
2026-12-07 after PF-046i; row 8, `TCS`, is no longer emitted and is demoted to
Tier B in section 4.3. See section 3.2 for the re-measurement.)

`Bytes` is the instruction length. `Clocks` is Ingot-4's cost (section 6:
one clock per byte fetched; everything executes in the clock of its last
byte). The real 4004 spends 8 clock phases per byte; Ingot-4 does not copy
that.

| # | Mnemonic | Encoding | Semantics (4-bit values, `CY` = carry) | Bytes | Clocks | Needed by (Nib construct) |
|---|---|---|---|---|---|---|
| 1 | `LDM N` | `1101 NNNN` | `ACC <- N` | 1 | 1 | every literal 0..15 (`LOAD_IMM`) |
| 2 | `LD Rn` | `1010 RRRR` | `ACC <- Rn` | 1 | 1 | every variable read |
| 3 | `XCH Rn` | `1011 RRRR` | swap `ACC` and `Rn` | 1 | 1 | every variable write / register move |
| 4 | `ADD Rn` | `1000 RRRR` | `{CY,ACC} <- ACC + Rn + CY` | 1 | 1 | `+%`, `+?`, `x + const` (`ADD`, `ADD_IMM`) |
| 5 | `SUB Rn` | `1001 RRRR` | `{CY,ACC} <- ACC + ~Rn + ~CY`; `CY=1` means *no borrow* | 1 | 1 | `-%`, `<`, `==`, `for` bound test |
| 6 | `IAC` | `1111 0010` | `ACC <- ACC + 1`; `CY <- (ACC was 15)` | 1 | 1 | `==` (`CMP_EQ` tail) |
| 7 | `CMA` | `1111 0100` | `ACC <- ~ACC` | 1 | 1 | `==` (`CMP_EQ`) |
| 8 | `TCS` | `1111 1001` | `ACC <- 9 + CY`; `CY <- 0` | 1 | 1 | *not emitted since PF-046i* (was `<`, `for`); Tier B |
| 9 | `FIM Pp,D` | `0010 PPP0`, `DDDD DDDD` | `R(2p) <- D[7:4]`, `R(2p+1) <- D[3:0]` | 2 | 2 | `u8` literals, `LOAD_ADDR` |
| 10 | `JCN C,A` | `0001 CCCC`, `AAAA AAAA` | if cond(C): `PC <- {page, A}` where `page` is the page of the *next* instruction | 2 | 2 | `if`/`else`, `for` (`BRANCH_Z/NZ`) |
| 11 | `JUN A12` | `0100 AAAA`, `AAAA AAAA` | `PC <- A12` | 2 | 2 | `for` back-edge, `if` join (`JUMP`) |
| 12 | `JMS A12` | `0101 AAAA`, `AAAA AAAA` | push (address of next instr); `PC <- A12` | 2 | 2 | every function call (`CALL`, incl. `_start -> main`) |
| 13 | `BBL N` | `1100 NNNN` | pop; `ACC <- N`; `PC <- popped` | 1 | 1 | every `return` (`RET` emits `BBL 0`) |
| 14 | `HLT` | `0000 0001` | stop; `halted <- 1`; `PC` advances past the `HLT` byte like any 1-byte instruction, then stays frozen (both oracles end at `HLT` address + 1; decided 2026-12-07 from the lock-step survey) | 1 | 1 | `_start` epilogue after `main` returns |
| 15 | `CLC` | `1111 0001` | `CY <- 0` | 1 | 1 | before every `ADD`/`SUB` (stale-carry fix) |
| 16 | `CMC` | `1111 0011` | `CY <- ~CY` | 1 | 1 | comparison tails (`<`, `>`, `<=`, `!=`, `for`) |
| 17 | `TCC` | `1111 0111` | `ACC <- CY`; `CY <- 0` | 1 | 1 | comparison tails (`==`, `<`, `for`) |

Rows 1-7, 9-17 (that is, everything except `TCS`) are the **16 opcodes that
plain Nib programs emit today**. The Nib-observed `JCN` conditions are `0x4` and
`0xC`; Ingot-4 implements the full 4-bit condition field anyway (bits: 3 =
invert, 2 = `ACC == 0`, 1 = `CY == 1`, 0 = `TEST` pin) because the extra
logic is a 4-input OR plus one XOR.

JCN condition truth table (`T` = test result, then optionally inverted):

```
 C3 C2 C1 C0 | T before invert          | jump taken when
 ------------+---------------------------+---------------------
  0  1  0  0 | ACC == 0                  | ACC == 0         (0x4)
  1  1  0  0 | ACC == 0, then inverted   | ACC != 0         (0xC)
  0  0  1  0 | CY == 1                   | CY == 1
  0  0  0  1 | TEST pin asserted         | TEST asserted
  any combo  | OR of the selected tests  | XOR with C3
```

**`TEST` polarity.** Ingot-4's `TEST` condition is **active high**: the pin at 1 makes
condition bit 0 true. On a real 4004 the `JCN` test condition fires when the `TEST`
pin is *low* (it is an active-low input), and both oracles hard-wire the pin, so they
never exercise either polarity. The model and the netlist define the active-high
reading; `TEST = 1` is therefore checked against the netlist alone
(`ISA-ingot4-step-model.md` section 2). The pin is sampled at the clock that executes
the `JCN`, which is its second clock.

### 4.3 Beyond the measured set (decisions)

| Tier | Opcodes | Decision |
|---|---|---|
| **A - core (16)** | rows 1-7 and 9-17 of the table | **Required in v1.** This is the contract. It is the measured set of plain Nib programs on 2026-12-07. |
| **A2 - `&` lowering (3)** | `CLB` (`0xF0`: `ACC <- 0, CY <- 0`), `RAL` (`0xF5`: `{CY,ACC} <- {ACC,CY}` rotated left through carry), `RAR` (`0xF6`: rotated right through carry) | **Implement in v1 (decided by the owner 2026-12-07, section 16 Q4).** Nib's `&` and `&&` are now compiled to a rotate-and-add sequence that uses these three. The cost is three decode terms plus a rotate mux on `ACC`/`CY`. |
| **B - free riders (2)** | `NOP` (`0x00`), `TCS` (`0xF9`) | **Implement in v1.** `NOP` is the all-zero byte (decodes to "do nothing", also what an unprogrammed ROM reads). `TCS` is no longer emitted but older compilers, hand-assembled programs and the oracles all define it, and the adder path (B forced to `1001`) already exists; dropping it would only save one decode term. (`CLC`, which Q4 originally listed under Tier B, graduated to Tier A because the compiler now emits it.) |
| **C - RAM profile (3)** | `SRC`, `RDM`, `WRM` | **Not in v1.** Backend-reachable, never emitted from Nib source. Specified as a later profile if Nib `static` variables are ever lowered to RAM. Adds 64+ flops of RAM and an address register. |
| **D - everything else** | `INC`, `ISZ`, `FIN`, `JIN`, `STC`, `DAC`, `DAA`, `KBP`, `DCL`, `WMP`, `WRR`, `WPM`, `WR0-3`, `RD0-3`, `RDR`, `SBM`, `ADM` | **Out of scope.** Unimplemented opcodes decode as `NOP` (documented, deterministic), so a stray byte never wedges the machine. The lock-step harness treats any golden program containing one as a harness error. |

> **Pointer (added with ING04).** The Tier C and Tier D opcodes above are specified, with
> their gap analysis, bricks, verification plan and slices, in
> [ING04](ING04-ingot-4x.md) (Ingot-4X, the full 4004-compatible chip). That spec does not
> change this table or Ingot-4 v1.

So **v1 hardware = 16 + 3 + 2 = 21 opcodes**; the *measured Nib subset*
is the 16 of Tier A (19 with `&`). The harness reports implemented opcodes not
yet exercised by any golden program (`NOP`, `TCS`, and any of `CLB`/`RAL`/`RAR`
until a golden program uses them) as "implemented, not yet exercised" (the
U-series unit programs of section 10.3 cover them).

`HLT` deviates from silicon 4004 (which has no halt). On Ingot-4 it sets a
`halted` flip-flop that freezes the PC and drives an output pin. It is
behaviourally identical to the oracles' `HLT` (07d).

---

## 5. Architectural state

```
   +------------------------------- Ingot-4 programmer's model ----------------+
   |                                                                            |
   |  ACC   4 bits   accumulator: implicit source/destination of arithmetic     |
   |  CY    1 bit    carry / not-borrow flag                                    |
   |  R0..R15  16 x 4 bits  index registers; pairs P0..P7 = (R0,R1) ... (R14,R15)|
   |  PC    W bits   program counter  (W = 12 architectural; 8 in TT profile)   |
   |  STACK 3 x W    return-address stack; 2-bit pointer; wraps silently        |
   |  HALTED 1 bit   set by HLT; freezes the machine until reset                |
   |                                                                            |
   +----------------------------------------------------------------------------+
```

- **Reset:** `PC=0, ACC=0, CY=0, R0..R15=0, stack pointer=0, HALTED=0`. (Both
  oracles start from all-zero state. Real silicon would not zero the register
  file for free; we pay for the reset on purpose so that simulation and silicon
  agree. Revisit if area is tight; see open question Q5.)
- **Stack:** three registers of `W` bits and a pointer that counts modulo 3.
  `push`: write slot `ptr`, then `ptr <- (ptr + 1) mod 3`. `pop`: `ptr <-
  (ptr - 1) mod 3`, then read slot `ptr`. There is no overflow or underflow
  detection: a fourth nested call silently overwrites the oldest return
  address, exactly like the oracles (`intel4004-gatelevel/stack.py`). Nib
  already refuses call graphs deeper than 2 user levels (the `_start` stub
  uses one).
  *(Revision 2026-12-14: that refusal is NOT implemented in the old route; see
  ING02 section 1.1 and 1.4. The IIR route will enforce it (ING02 slice S3).)*
- **Flip-flop budget** (state bits):

| State | W=12 | W=8 (TT profile) |
|---|---:|---:|
| R0-R15 | 64 | 64 |
| ACC + CY | 5 | 5 |
| PC | 12 | 8 |
| Stack (3W + 2) | 38 | 26 |
| HALTED | 1 | 1 |
| Fetch phase + instruction byte (section 6) | 9 | 9 |
| **Total** | **129** | **113** |

(Compare the gate-level oracle's 120 for the same architectural state without
our fetch state; its RAM and status flops are the reason its total is in the
thousands. Source: 07d2.)

### 5.1 The ISA step model

The state above, plus the two instruction bytes and the `TEST` pin, is the whole
input of one instruction. `ISA-ingot4-step-model.md` states that function once
(`step(state, byte0, byte1, test) -> (state', consumed)`), including the rules
this section leaves implicit (halted, undefined opcodes, `PC` wrap, `sp = 3`), and
the Rust crate `ingot4-isa` implements it over `hw_proof::BvDomain` so the same
text is executable and bit-blastable (issue #20805). It is the specification side
of the whole-CPU refinement (VER18 section 5.6).

---

## 6. Microarchitecture

### 6.1 Execution model: one byte per clock

The oracles execute one *instruction* per `step()`. Ingot-4 is a classic
byte-serial machine, designed to be as small as it can be and easy to draw:

- Every clock, the CPU puts `PC` on the address bus, reads one byte from
  program memory, and increments `PC`.
- A one-bit **phase** register says whether the byte just read is the *first*
  byte (phase 0) or the *second* byte (phase 1) of a two-byte instruction.
- One-byte instructions execute in the clock that reads them. For two-byte
  instructions the first byte is latched into an 8-bit **instruction register
  (IR)** and the instruction executes in the clock that reads the second byte.
- There is no pipeline, no microcode, no wait states in the core: program
  memory must answer in the same clock (section 7 explains how the chip pins
  honour this).

```
 clock:   1        2        3        4        5
 PC:      0x000    0x001    0x003    0x004    0x005 ...
 fetch:   50       03       D5       B2       D7        (the 5+7 program: JMS 3; HLT; LDM 5; XCH R2; LDM 7 ...)
 phase:   0        1        0        0        0
 action:  latch    JMS 3    LDM 5    XCH R2   LDM 7
          0x50     (2nd byte; push 0x002, PC <- 3)
```

Because `PC` has already advanced past the second byte when a two-byte
instruction executes, the *return address* for `JMS` is simply the current
`PC` (no `+2` adder), and the JCN page is `PC[W-1:8]`, which equals
`(address of JCN + 2) & 0xF00` - the value both oracles use.

### 6.2 Datapath

```
                       +------------------+
 program byte --->  IR/decode  --- control lines --->  (everything below)
                       +------------------+

   Rn read mux (16:1 x 4)                    ACC (4 DFF)      CY (1 DFF)
        |                                       |   ^            |   ^
        v                                       v   |            v   |
   +-----------+   B operand   +-----------------------------------------+
   | invert?   |-------------->|   4-bit adder  (ripple of full adders)  |
   +-----------+               |   A = ACC,  B = Rn or ~Rn or 0 or 9|CY   |
                               |   cin = CY or ~CY or 1 or 0             |
                               +-----------------------------------------+
                                        |  sum[3:0], cout
                                        v
                          result mux: LDM imm | LD Rn | adder | ~ACC | TCS
```

One adder serves `ADD`, `SUB` (B inverted, carry-in inverted), `IAC` (B = 0,
cin = 1) and, with B forced to `1001`, `TCS`. `CMA` is a bank of four `NOT`
gates through the result mux; `TCC` and `CLB` are constants into the same mux;
`RAL`/`RAR` are wire permutations of `{CY,ACC}` (no logic, just routing into
the mux). `CLC` and `CMC` only touch the carry flop. `XCH` writes `ACC` to `Rn` and `Rn` to `ACC` in
the same clock (two independent write ports; the register file's write data
mux selects `ACC`, and the accumulator's write mux selects `Rn`).

`SUB`, spelled out (so the inverted carry is never a surprise):

```
 SUB Rn :   ACC <- ACC + ~Rn + (1 - CY)           CY <- carry out

 ACC=5 Rn=3 CY=0:  0101 + 1100 + 1 = 1 0010  -> ACC=2, CY=1  (5-3=2, no borrow)
 ACC=3 Rn=5 CY=0:  0011 + 1010 + 1 = 0 1110  -> ACC=14, CY=0 (3-5=-2 mod 16, borrow)
```

`ADD` is the full-adder truth table, four times in a chain:

```
 a b cin | sum cout          sum  = a XOR b XOR cin
 --------+---------          cout = (a AND b) OR (cin AND (a XOR b))
 0 0  0  |  0    0
 0 0  1  |  1    0
 0 1  0  |  1    0
 0 1  1  |  0    1
 1 0  0  |  1    0
 1 0  1  |  0    1
 1 1  0  |  0    1
 1 1  1  |  1    1
```

### 6.3 Control: the decoder

The decoder is a pure combinational function of `(IR/phase, byte)`. It
produces: register read index, register write enable and source, `ACC` write
source, `CY` write source, `PC` source (`+1`, `JUN/JMS target`, `JCN target`,
`stack top`), stack push/pop, `halted` set, `phase` next. It is the part of
the 4004 gate-level model that `decoder.py` already expresses as AND/OR/NOT
networks; the netlist builder reuses that recipe (section 9).

### 6.4 Block interfaces as built (`ingot4-netlist`, 2026-12-07)

The Rust crate `ingot4-netlist` (#21019) builds the six blocks on
`hnl-builder`. Its tests pin every behaviour below. The top-level netlist
(#20797) wires to these interfaces.

**ALU operation code** (`alu_op`, 4 bits):

| Code | Op | Code | Op |
|---:|---|---:|---|
| 0 | `HOLD` (ACC and CY unchanged) | 7 | `CMC` |
| 1 | `PASS_B` (`LD`: ACC <- B) | 8 | `TCC` |
| 2 | `ADD` | 9 | `CLB` |
| 3 | `SUB` | 10 | `RAL` |
| 4 | `IAC` | 11 | `RAR` |
| 5 | `CMA` | 12 | `TCS` |
| 6 | `CLC` | 13-15 | reserved: behave as `HOLD` |

The decoder never emits 13-15. They are defined as `HOLD` so that every
input has a deterministic result, which the decoder and ALU proofs rely on.

**Other block contracts:**
- **Decoder.** It is a pure function of `(phase, IR, byte)`. One-byte
  instructions assert their lines in phase 0 (the clock that reads them,
  section 6.1) and nothing in phase 1; a two-byte instruction asserts only
  `next_phase` in phase 0 and its completion lines (`jcn`, `fim_we`, `jump`,
  `push`) in phase 1. So the phase-0 clock of a *two-byte* opcode asserts no
  write enable, and a phase-1 clock of a one-byte opcode asserts nothing.
- **Unimplemented opcodes are one byte.** A Tier C/D opcode that is two bytes
  on the 4004 (`ISZ`, and `SRC`, which shares `FIM`'s `0x2_` row with an odd
  low nibble) decodes as a one-byte `NOP`. Its second byte is fetched as a new
  instruction. Only `FIM` (even low nibble) and the Tier A two-byte
  instructions take a second byte.
- **PC.** `pc.next = pc + en` (W bits, wrapping). `JMS` pushes `pc.next`, so
  the return address is the byte after the `JMS` operand.
- **Register file.** It has two write ports: `XCH` writes `ACC` through port 0
  and `FIM` writes `R(2p)` and `R(2p+1)` through ports 0 and 1 in one clock. If
  both ports write the same register in one clock, port 1 wins. The decoder never does this, and
  the rule is pinned so the behaviour is still defined.
- **Return stack** (3 deep). If push and pop are both asserted, push wins.
  Underflow wraps silently, like the 4004. Internal slot numbering is an
  implementation detail. Lock-step compares the stack as the oracles expose
  it (section 10.1), and the observable behaviour is identical. The pointer is
  two bits, so the value 3 exists but is unreachable from reset; as built it
  indexes like 2, a push writes slot 2 (section 5 numbering) and wraps to 0,
  and a pop goes to 2 (a pop reads slot 1 in section 5 numbering).
- **Reset** dominates the clock for every flop (asynchronous, section 5).
- **TEST pin.** It is a live input of the `JCN` condition (section 7.3). The
  oracles hard-wire it to 0, so every lock-step run ties `TEST` low (section
  10.1).

---

## 7. Memory and I/O architecture

### 7.1 What programs need

| Need | v1 | Evidence |
|---|---|---|
| Program memory (ROM) | **Yes.** Nib programs: 8 to 41 bytes (5+7: 12 B; Fibonacci unrolled: 32 B; the multiply loop: 41 B). | measured in section 10.3 |
| Data RAM | **No.** Nib variables live in `R0..R15`; no `SRC/RDM/WRM` emitted. | section 3.2 |
| I/O instructions | **No.** Nib has no I/O (backend turns `SYSCALL` into a comment). | NIB01 |
| Observing results | Needed for demos: some way to see `Rn`/`ACC`. | section 7.4 |

### 7.2 Decision: where does program memory live?

This is the real architectural decision, because the chip's pin count is
tiny. **Tiny Tapeout limits must be re-verified against the current Tiny
Tapeout documentation and the target shuttle before any commitment** - the
figures below are from memory of the recent shuttles and are used only to size
the options: a project gets a small number of standard-cell "tiles" (a 1x1
tile is on the order of a thousand to two thousand standard cells; larger
multiples exist at higher cost), and a fixed digital interface of **8
dedicated inputs (`ui_in`), 8 dedicated outputs (`uo_out`), 8 bidirectional
pins (`uio`)**, plus `clk`, `rst_n` and `ena`. Flip-flops are about 20-25
square microns each in sky130, so ~130 flops plus muxing and adder logic is a
plausible ~1,500-2,500 cells - *possibly* one tile, more likely two. That
estimate must be replaced by a Yosys `stat` number (PF-046e) and the real
tile size.

**Option A - on-chip ROM (hard-wired program).**
The ROM is synthesised as combinational logic (a `case` table) inside the
chip.
- Pros: self-contained chip; no external board; nothing to wire; the demo
  "just runs" after reset.
- Cons: the program is fixed at tape-out; 256 bytes of arbitrary content is
  roughly a thousand-plus extra cells (more than the CPU), so realistic ROM is
  32-64 bytes; no way to run a different Nib program on the fabricated chip.
  That undermines the story ("runs programs compiled by our Nib compiler").

**Option B - external ROM over the pins (RECOMMENDED for silicon).**
The chip drives the program address on output pins and reads the instruction
byte from input pins; something outside (the Tiny Tapeout demo board's
microcontroller, an FPGA, a small EEPROM) answers.
- Pros: the smallest possible core (no ROM cells); *any* Nib program runs
  (re-flash the external ROM image); fits the byte-per-clock design directly
  (8 input pins = one instruction byte); lets us demo "compile Nib, load hex,
  watch the chip run".
- Cons: needs external hardware; combinational round trip (address out,
  data in) must fit in a clock period, which is trivially true at the slow
  clocks (kHz to low MHz) a demo board supports.
- Pin cost: 8 data in + address out. With **PC width W=8** (a 256-byte code
  window: more than 6x our largest golden program) the address is exactly the
  8 `uo_out` pins and every `JCN` target is in-page by construction, which
  also removes the page-boundary corner case from the TT profile.

**Option C - small boot ROM + external.**
Combine a 16-32 byte on-chip ROM (e.g. a self-test) with the external bus.
- Pros: chip does something visible without the external ROM.
- Cons: mux and address decode logic; a second code path to verify; the
  self-test content is a hard-wired program again.
- Verdict: a stretch refinement, not v1.

**Recommendation.**
1. **Tiny Tapeout profile = Option B, W=8**, external instruction memory.
   Rationale: smallest silicon, maximum teaching value (any program), and the
   pin map below fits with a spare pin.
2. **FPGA profile = W=12**, program ROM inside the FPGA (yosys `$readmemh`
   from the Nib hex) wrapped around the *same* core netlist. The ROM is a
   small hand-written behavioural wrapper and is explicitly *outside* the
   "only our gates" claim (state this on the product page).
3. Keep the core netlist parametric in W (8 or 12) and generate both profiles
   from the same builders. The lock-step harness compares `PC` modulo `2^W`
   and rejects (as a harness error, not a CPU error) any golden program longer
   than `2^W` bytes.
4. Defer RAM, Option A and Option C. Revisit only if the owner wants a
   standalone chip.

### 7.3 Pin map (Tiny Tapeout profile, W=8; verify against current docs)

```
 ui_in[7:0]   IN   instruction byte from external ROM (while HALTED: ui_in[3:0] = register peek select)
 uo_out[7:0]  OUT  PC[7:0]  -> external ROM address
 uio[3:0]     OUT  ACC[3:0]   (while HALTED: R[ui_in[3:0]], the "peek", see 7.4)
 uio[4]       OUT  CY
 uio[5]       OUT  HALTED
 uio[6]       OUT  PHASE (1 = the byte on ui_in is the second byte of a 2-byte instruction)
 uio[7]       IN   TEST (JCN bit 0 condition); tie low if unused
 clk, rst_n   IN   clock, active-low reset; `ena` unused
```

`uio_oe` therefore is `0111_1111` (bit 7 input). The top-level module
needs the shuttle's naming convention (`tt_um_...`) and exactly its port list
- a thin wrapper around the core, verified against the current template.

As built (2026-12-21, section 14): `ui_in` is the core's `rom_data`, `uo_out`
its `rom_addr`, `uio_out[3:0]` its `dbg`, `uio_out[4]`/`[5]`/`[6]` its
`cy`/`halted`/`phase`, `uio_in[7]` its `test`; `rst_n` reaches the core through
a 2-flop reset synchronizer (14.2); `ena` and `uio_in[6:0]` are unused.

### 7.4 Observing results (debug peek)

Nib programs end with `BBL 0` then `HLT`, so `ACC` is `0` at halt, and the
interesting values live in `R2..R15`. The cheapest way to read them on a
pin-starved chip: when `HALTED = 1` the external system drives `ui_in[3:0]`
with a register number and the chip shows `R[n]` on `uio[3:0]`. Cost: the
register read mux already exists (it serves `LD Rn`); this only adds a 2:1
mux on the read index and on the output pins (about 8 cells). The ISA is not
changed. In simulation the harness uses a direct state probe instead; the peek
logic is verified separately (it is netlist-only logic, not part of the
oracles).

---

## 8. Block diagram

```
                              +-------------------------------+
   clk, rst_n ----------------+           CONTROL              |
                              |  phase DFF | IR (8 DFF) | HALTED|
                              |  decoder (AND/OR/NOT network) |
                              +------+---------------+--------+
                                     | control lines |
        +----------------------------+               +--------------------------+
        |                                                                       |
        v                                                                       v
 +-------------+   address   +-----------+  PC+1 / target / stack top  +-----------------+
 | PC (W DFF)  |------------>| program   |                              | RETURN STACK    |
 | +1 half-add |<------------| memory    |                              | 3 x W DFF + ptr |
 +------+------+   (pins:    | (external |                              | push / pop mux  |
        |           uo_out)  |  ROM)     |                              +--------+--------+
        |                    +-----+-----+                                       ^
        |                          | instruction byte (pins: ui_in)              |
        |                          v                                             |
        |                       IR / decode ---------------------------------------+
        |
        v                                  +---------------------------------+
 JCN/JUN/JMS targets ------------------>   |  REGISTER FILE  16 x 4 DFF      |
                                           |  write-enable decode, read mux  |
                                           +--------+------------------+-----+
                                                    | Rn               ^ write data
                                                    v                  |
                                           +-----------------+   +-----+------+
                         LDM imm --------->|  4-bit ALU      |-->|  ACC (4)   |
                         ~ACC ------------>|  full adders    |   |  CY  (1)   |
                         9+CY (TCS) ------>|  + result mux   |<--+            |
                                           +-----------------+   +------------+
```

---

## 9. Mapping of each block to existing gate recipes

The netlist builders (PF-046c) are *generators*: functions (Rust `hnl-builder`; the frozen Python lane used Python) that emit
`gate-netlist-format` instances and nets using the same structure as the
existing simulation code, so each block can be compared with its counterpart.

| Ingot-4 block | Recipe to follow (existing code) | Netlist cells | Notes |
|---|---|---|---|
| Full adder, 4-bit ripple adder | `arithmetic/adders.py` (`half_adder`, `full_adder`, `ripple_carry_adder`) | `XOR2`, `AND2`, `OR2` | Reproduce the same gate structure so gate counts line up |
| ALU (add, sub, inc, complement) | `arithmetic/alu.py`, wrapped by `intel4004_gatelevel/alu.py` (`GateALU`) | adder + `XOR2`/`MUX2` operand conditioning | `SUB` = invert B and carry-in |
| D flip-flop, registers | `logic_gates/sequential.py` (`register`, flip-flops) | `DFF_R` (or `DFF` + sync reset logic) | **Needs the DFF primitive (section 11, item 1)** |
| Register file R0-R15 | `intel4004_gatelevel/registers.py` (`RegisterFile`) | 64 `DFF_R`, 4-to-16 decoder, 16:1 mux x 4 | write-enable via `MUX2` feedback |
| Accumulator, carry | `registers.py` (`Accumulator`, `CarryFlag`) | 5 `DFF_R` + write muxes | |
| Program counter + increment | `intel4004_gatelevel/pc.py` | W `DFF_R` + W half-adder chain + `MUX2` | `increment2` is *not* needed (byte-serial fetch) |
| Return stack | `intel4004_gatelevel/stack.py` (`HardwareStack`) | 3W `DFF_R`, 2-bit mod-3 pointer, W-bit `MUX2` read/write select | |
| Decoder | `intel4004_gatelevel/decoder.py` (`decode`) | `AND2/3/4`, `OR2/3/4`, `NOT` | Reduced to the 21 opcodes of 4.2/4.3; unmatched = `NOP` |
| Fetch phase, IR, HALTED | new (tiny) | 10 `DFF_R` + logic | Not in the oracles; behaviour must be invisible at instruction boundaries |
| TT wrapper, debug peek | new, netlist-only | `MUX2` | Verified separately |

Honest accounting: the oracle's `gate_count` helper is an *estimate*
(`~1,014` gates for the non-RAM core, partly hard-coded numbers). The
authoritative count is whatever Yosys `stat` reports on the written netlist.

---

## 10. Verification plan

### 10.1 The three-way lock-step harness

```
                           Nib source
                              |  nib-compiler
                              v
                       4004 binary (+ Intel HEX)
              +---------------+----------------+
              v               v                v
   intel4004-simulator   NETLIST on        intel4004-gatelevel
     (behavioural)       a netlist sim      (gate-level, oracle 2)
      oracle 1           (Ingot-4)
              |               |                |
              +------ per-instruction traces --+
                              |
                         compare
```

All three run the *same bytes*. After every retired instruction each side
reports the tuple

`(pc_before, mnemonic, acc, carry, r0..r15, stack_ptr, stack_slots, halted)`

and the harness asserts equality, stopping at the first difference and
printing the last 5 instructions of all three. Notes:

- The netlist machine takes 1-2 clocks per instruction (section 6); the
  harness samples *at the instruction boundary* (the clock that executes the
  instruction), so clock counts differ by design and are not compared.
- The oracles' traces differ in shape (`StepTrace` vs `GateTrace`); the
  harness normalises both into the tuple above. Maximum step counts must be
  identical on all three (a mismatch here earlier produced a *false* divergence
  report during the survey - keep a single `max_steps`).
- "Netlist on `hardware-vm`" is the Rust HNL simulator `hardware-vm::hnl`
  (#21017); the Rust lock-step crate `cpu-lockstep` (#20807) wraps the three
  runs behind oracle adapters. The spec requirement is "our netlist, executed
  by our own simulator", not a particular class name.
- The harness never edits an oracle. A mismatch is a bug in the netlist (or in
  the compiler), and the fix lands there.
- **Where the oracles cannot vote.** The first `cpu-lockstep` slice
  (2026-12-07) found three places where the oracles differ from this spec or
  from each other. The harness pins all three as `OBSERVED` tests.
  - **Tier-D bytes** (`0x02`–`0x0F`, `0xFE`–`0xFF` and the rest of
    section 4.3 Tier D): both oracles *reject* them, but Ingot-4 decodes them
    as `NOP`. Lock-step therefore stops with a clean harness error on such a
    byte. The decode-as-`NOP` rule is checked against the Rust ISA model and
    the decoder proof (section 10.2, U3), not by oracle vote.
  - **PC wrap:** `intel4004-simulator` refuses a fetch past 4 KiB, while
    `intel4004-gatelevel` wraps its 12-bit PC to 0. This spec's PC is `W` bits
    and wraps, which agrees with the gate-level oracle at `W=12`. At the Tiny
    Tapeout width `W=8` the netlist wraps at 256 bytes, where neither oracle
    does. Golden programs therefore stay under 256 bytes (all of G1–G7, G5e
    and U1 do), and wrap behaviour is a netlist-only check.
  - **PC after `HLT`:** see row 14. The netlist must match the oracles:
    `PC` ends one past the `HLT` byte.
  - **`TEST` pin:** both oracles hard-wire `TEST` to 0, while the netlist has
    it as a live input (section 6.4). The netlist adapter ties it low, so
    `JCN` on the `TEST` condition is compared only for `TEST = 0`. The
    `TEST = 1` direction is a netlist-only check against the ISA model.

### 10.2 Block-level checks (PF-046c; Rust `ingot4-netlist` + `hw-proof`)

Each builder is compared with its `intel4004-gatelevel` counterpart:
exhaustively where the input space allows (ALU: 4+4+1 input bits, all `ADD`
and `SUB` cases for all `CY`; decoder: all 256 bytes), randomly with a fixed
seed elsewhere (register file, PC, stack, with sequences that overflow the
3-level stack on purpose).

### 10.3 Golden programs

Re-measured on 2026-12-07 with the Rust `nib-compiler` (`compile_source`) and
`intel4004-simulator` (run from reset, step limit 100,000), after PF-046i. The
measurement was done in a throwaway scratch test (not committed): compile each
source, run to `HLT`, read `registers`, `accumulator`, `carry` and `halted`.
Register layout: `v1`/`R1` is the return-value register, and each `let` takes
the next free register from `R2`; a `for` loop takes two more (the loop
variable and its evaluated-once bound) and the comparison temporary is the
next. `R0`, unlisted registers, `ACC` and `CY` are `0` at halt (the final
instruction is `BBL 0`, then `_start` executes `HLT`). Steps are retired
instructions, including `HLT`.

| ID | Program (Nib source) | Bytes | Expected final state (all halted, `ACC=0`, `CY=0` unless noted) | Steps | Exercises |
|---|---|---:|---|---:|---|
| **G1** | `fn main() { let a: u4 = 5; let b: u4 = 7; let c: u4 = a +% b; }` | 12 | `R2=5 R3=7 R4=12` | 11 | `LDM XCH CLC LD ADD JMS BBL HLT` |
| **G2** | Fibonacci, **unrolled**: `fn main() { let f0: u4 = 0; let f1: u4 = 1; let f2: u4 = f0 +% f1; let f3: u4 = f1 +% f2; let f4: u4 = f2 +% f3; let f5: u4 = f3 +% f4; let f6: u4 = f4 +% f5; let f7: u4 = f5 +% f6; }` | 32 | `R2..R9 = 0 1 1 2 3 5 8 13` | 31 | long `CLC/LD/ADD/XCH` chains |
| **G3** | `fn inc(x: u4) -> u4 { return x +% 1; } fn main() { let y: u4 = inc(5); }` | 18 | `R1=6 R2=6` | 15 | nested `JMS`/`BBL`, stack push/pop |
| **G4** | `fn main() { let x: u8 = 100; let y: u8 = 27; }` | 8 | `R2=1 R3=11` (the pair `P1` holds the second literal; see 3.3) | 5 | `FIM` |
| **G5** | `fn main() { let a: u4 = 3; let b: u4 = 0; if a == 3 { b = 9; } else { b = 1; } }` | 26 | `R2=3 R3=9 R4=1 R5=3` (the **then** arm: `b=9`) | 21 | `CLC SUB CMA IAC TCC JCN JUN` |
| **G5e** | the same program with `a = 4` (the **else** arm) | 26 | `R2=4 R3=1 R4=0 R5=3` | 20 | the other `JCN` direction |
| **G6** | `fn mul(a: u4) -> u4 { let r: u4 = 0; for i: u4 in 0..4 { r = r +% a; } return r; } fn main() { let p: u4 = mul(3); }` | 41 | `R1=12 R2=12 R3=12 R4=4 R5=4` (`R1` is the return value; `R2` is `a` inside `mul` and `p` in `main`; `R3=r`; `R4=i`; `R5` the bound) | 101 | `for` loop: `SUB CMC TCC JCN JUN`, accumulate, call and return value |
| **G7** | Fibonacci in a loop: `fn main() { let a: u4 = 0; let b: u4 = 1; for i: u4 in 0..7 { let t: u4 = a +% b; a = b; b = t; } }` | 37 | `R1=1 R2=13 R3=5 R4=7 R5=7` (`a=F(7)=13`; `b=F(8)=21 mod 16=5`; `R4=i=7`; `R5` the bound) | 180 | loop-carried state, `let` inside a loop body |
| **U1** | hand-assembled `CLC; ADD`, and `CLC`/`CMC`/`TCC` carry cases | few | per 07d | - | Tier A carry instructions |
| **U2** | hand-assembled `CLB`, `RAL`, `RAR`, and the Nib `x & y` programs over all 256 `u4` pairs | few / one per pair | per 07d; `x & y` agrees with Rust `x & y` | - | Tier A2 |
| **U3** | hand-assembled `NOP`, `TCS`, and every Tier-D byte (decodes as `NOP`) | few | per 07d for `NOP`/`TCS`; Tier D is a *netlist-only* spec check, not an oracle comparison | - | Tier B and the decode default |

Hex images (for the ROM models and the fixtures): G1
`500301d5b2d7b3f1a283b4c0`; G2
`500301d0b2d1b3f1a283b4f1a384b5f1a485b6f1a586b7f1a687b8f1a788b9c0`; G3
`500b01d1b1f1a281b1c0c0d5b25003a1b2c0`; G4 `5003012264221bc0`; G5
`500301d3b2d0b3d3b5f1a295f4f2f7b4a41417d9b34019d1b3c0`; G6
`502201d0b3d0b4d4b5f1a495f3f7b6a6141ef1a382b3d1b1f1a481b44009a3b1c0c0d3b25003a1b2c0`;
G7 `500301d0b2d1b3d0b4d7b5f1a495f3f7b6a61424f1a283b6a3b2a6b3d1b1f1a481b4400bc0`.
(G5e differs from G5 only in the value of `a`: byte 4 is `D4` (`LDM 4`)
instead of `D3`. Byte 8, the comparison literal, stays `D3`.) The committed
fixtures under `code/specs/data/ingot4/golden/` (ING00) are generated from the
compiler by a Rust `gen` binary, and a `check` binary fails if the compiler
output drifts; the hex above is the 2026-12-07 snapshot.

What changed against the 2026-11-30 table: every `CLC` insertion changed the
byte lengths (G1 19 -> 12 B because the `_start` stub no longer emits
`LDM 0; XCH R0` and the dead temporaries are gone; G2 44 -> 32 B; G3 26 -> 18
B; G4 14 -> 8 B), the register numbering shifted (`R1` is now the return
register and temporaries are reused), and **G5's old expected state encoded
the inverted-`==` bug (the wrong arm) and is replaced** (G5 takes the then arm;
G5e is new). G6 and G7 were specified but "blocked"; they are now written out
in full, measured, and **required**.

Acceptance for the plan: G1-G7 and U1-U3 agree three ways (behavioural
simulator, Ingot-4 netlist on the Rust HNL simulator, `intel4004-gatelevel`).
All of G1-G7 were verified by running the compiler's bytes on the behavioural
simulator; the gate-level oracle agreement is part of the harness (#20807) and
is not claimed until that lands.

Disassembly of G1, to make the byte-serial walk concrete:

```
 addr  bytes   asm            effect
 000   50 03   JMS 0x003      push 0x002; PC = 3
 002   01      HLT            (reached after main returns)
 003   D5      LDM 5          _fn_main
 004   B2      XCH R2         a = 5
 005   D7      LDM 7
 006   B3      XCH R3         b = 7
 007   F1      CLC            (the stale-carry fix: clear carry before ADD)
 008   A2      LD  R2
 009   83      ADD R3         ACC = 12
 00A   B4      XCH R4         c = 12
 00B   C0      BBL 0          pop 0x002; ACC = 0
```

---

## 11. The critical path

This section was written on 2026-11-30 as a list of gaps. It is kept, with
status, because it is the order in which the pieces had to exist. **Revised
2026-12-07: every remaining item is implemented in Rust** (the owner's
decision); the Python work that already exists (PF-046b `HnlSimulator`,
PF-046c `nibble4-netlist` builders) is a **frozen earlier lane**: it stays as
it is, nothing new depends on it, and the Rust kit supersedes it. ING00
describes the kit as a chip-independent set of crates that every later Ingot
chip reuses.

| # | Gap (as found 2026-11-30) | Status and where it lands now | Issue |
|---|---|---|---|
| **1** | No executable flip-flop; `hardware-vm` evaluated `ContAssign` only. | Python `HnlSimulator` exists (frozen). Rust: cycle-accurate HNL simulator in `hardware-vm::hnl`. | #21017 |
| **2** | No HNL executor (`hardware-vm` consumed HIR, not HNL). | Same item; plus `flatten()` and the rules R8/R9/R10/R13 in `gate-netlist-format` so a hierarchical netlist can be simulated and proved. | #21016, #21017 |
| **3** | `synthesis` and `hdl-elaboration` are combinational only. | Still **not on the critical path**: the netlist is generated structurally. | - |
| **4** | No HNL -> structural Verilog writer. | Rust `hnl-verilog`. | #20809 |
| **5** | Stack/regs/pc recipes only as simulation code. | Python builders exist (frozen). Rust: `hnl-builder` (with block hierarchy, #20798) and the six Ingot-4 blocks in `ingot4-netlist`, then the top-level core. | #21018, #21019, #20797 |
| **6** | Nib backend defects (3.3). | **Done** (PF-046i; PRs #20601, #20602, #20604, #20605, #20608, #20612, #20614, #20616, #20628). | - |
| **7** | Real `sky130_fd_sc_hd` cell data. | Unchanged: irrelevant if the Tiny Tapeout flow does the physical work. | - |

Dependency order now: `gate-netlist-format` flatten and rules -> HNL simulator
-> `hnl-builder` -> blocks -> top-level core -> `cpu-lockstep` -> Verilog
writer -> external oracles -> FPGA/Tiny Tapeout. The verification track
(`hnl-aig`, `hw-proof`, the Warrant Rust-lane profile, VER29 linking) runs
beside it and is specified in ING00.

---

## 12. External oracles

Our simulators check each other; external tools check *us*:

- **Verilator** (installed locally): `verilator --lint-only -Wall` on the
  structural Verilog from PF-046e must be clean (the writer has to produce
  legal, lint-clean Verilog, including no unintended latches or width
  mismatches). Stretch: a Verilator C++ testbench replays golden programs and
  its trace is compared to the harness trace (a fourth vote).
- **Yosys** (*not installed locally today*): `read_verilog; synth -top
  ingot4_core; stat` reports a **real gate/cell count and flop count**, which
  replaces our estimates (sections 5, 7.2). Also `equiv`-style miter checks
  against a second independently generated netlist are possible later.
- **iverilog / nextpnr / icepack**: not installed; needed for sections 13-14.

Toolchain setup (installing yosys, nextpnr, an iCE40 programmer) is a
local-machine action tracked with the Verilog writer (#20809) and the Tiny
Tapeout package (#21022), not part of this spec PR.

---

## 13. FPGA path

```
 Ingot-4 netlist (HNL JSON)
        |  PF-046e: HNL -> structural Verilog writer
        v
 ingot4_core.v  (+ fpga_top.v: ROM from Nib hex via $readmemh, clock divider, pin map)
        |  yosys  synth_ice40  -top fpga_top
        v
 nextpnr-ice40 --<device> --package <pkg> --pcf ingot4.pcf
        |
        v
 icepack  ->  .bin   ->  iceprog / openFPGAloader   (board)
```

Notes:
- `real-fpga-export/toolchain.py::to_ice40` already shells out to yosys,
  nextpnr and icepack; PF-046e supplies the missing HNL-to-Verilog front half.
- Our own `fpga-bitstream` (iCE40 record stream) is *not* a configuration
  memory layout and cannot program a board; the practical route is yosys +
  nextpnr.
- Board and pin file are a hardware decision (an iCE40 development board).
  A `.pcf` pin file is needed; outputs `PC`, `ACC`, `CY`, `HALTED` map to
  LEDs or header pins, a slow clock comes from a divider.
- FPGA profile: `W=12`, ROM inside the FPGA, program loaded from the Nib hex.

---

## 14. Tiny Tapeout path

### 14.1 Flow

```
 HNL -> structural Verilog (hnl-verilog)  +  tt_um_adhithyan15_ingot4 wrapper (fixed template, hand-written)
   -> package laid out exactly like the root of a Tiny Tapeout project repo:
        info.yaml, src/*.v, docs/info.md, test/, LICENSE, .github/workflows/test.yaml
   -> (owner) project repo from the Tiny Tapeout template; copy the package over it
   -> GitHub Actions: our Verilog-testbench job, then the template's gds / gl-test / viewer jobs
   -> shuttle submission
```

The package is generated by the Rust program `code/programs/rust/ingot4-tt-package`
(`gen` writes `package/`, `check` regenerates in memory and fails on any byte of
drift). Nothing in it is written by hand except the generator itself.

### 14.2 What we supply

`src/` Verilog (`ingot4_top_w8.v`, the core written by `hnl-verilog` and
byte-identical to the committed golden, and `tt_um_adhithyan15_ingot4.v`, the wrapper),
`info.yaml`, `docs/info.md`, `LICENSE`
(MIT), `test/tb.v` plus the program images and expectations, `test/Makefile`
and `.github/workflows/test.yaml`.

**Test decision (owner, 2026-12-21): the test is a Verilog testbench, not
cocotb, and we ship no Python.** `test/tb.v` is Verilog-2001: it models the
external ROM with `$readmemh`, resets the chip, runs each golden program
(G1-G7, G5e and U1) until `HALTED` or a cycle budget, reads every register
through the debug peek (7.4) plus `ACC` and `CY` and compares them with the
expected final state in the golden corpus, then writes JUnit `results.xml`
itself (one `<testcase>` per program, a `<failure>` on a mismatch or a timeout).
The Makefile writes a failing `results.xml` first, so a simulator that crashes
can never look green. The same testbench runs on the RTL (default) and on the
hardened gate-level netlist (`GATES=yes`, power pins connected under `GL_TEST`).
The program images and expectations in `test/` are generated from
`code/specs/data/ingot4/golden/` by `gen`, never typed.
It also checks the fixed pins (`uio_oe = 0111_1111`, `uio_out[7] = 0`), `PHASE`
(0 after reset and at halt; 1 for exactly the cycles that fetch a second byte),
that a halted chip clocked further with a non-zero `ui_in[7:4]` keeps `HALTED`,
`PC` and every register, and the `TEST` pin: two small `JCN` programs (`T1a`,
`uio_in` = `80`; `T1b`, `uio_in` = `7F`) land in different places. Their
expectation is not in the golden corpus (the 4004 oracles tie `TEST` low): it
comes from the `ingot4-isa` model and is cross-checked on the netlist simulator
by `gen`. An expectation file that is short or missing fails by construction.

Template facts this relies on, verified 2026-12-21 against
`TinyTapeout/ttsky-verilog-template` (main) and `tt-gds-action@ttsky27a`. They
move; re-verify (owner action 6):

- The GDS action builds from the repository **root**: `info.yaml`, `src/*.v`,
  `docs/info.md`, `test/`.
- `info.yaml` is `yaml_version: 6`: `title`, `author`, `discord`,
  `description`, `language` (`Verilog`), `clock_hz`, `tiles` (`1x1` ...),
  `top_module` (must start `tt_um_`, should be unique), `source_files` (every
  file in `src/`), and a `pinout` with all 24 keys `ui[0..7]`, `uo[0..7]`,
  `uio[0..7]`.
- The top module's ports are exactly
  `input wire [7:0] ui_in, output wire [7:0] uo_out, input wire [7:0] uio_in,
  output wire [7:0] uio_out, output wire [7:0] uio_oe, input wire ena,
  input wire clk, input wire rst_n` (`rst_n` is active low and arrives
  asynchronously from the board).
- The template's `test.yaml` runs `cd test; make clean; make` and checks
  `results.xml`; ours replaces the Python/cocotb steps with a plain shell check
  of `results.xml`.
- The gate-level test action is not ours and cannot be changed: it copies the
  hardened netlist to `test/gate_level_netlist.v`, runs `make clean` then
  `GATES=yes make` in `test/`, and requires `test/results.xml` to exist with no
  `<failure` and no `<error`. The action installs cocotb 1.8.0
  whether or not `test/requirements.txt` exists (with no such file it applies
  that grep check), so cocotb is installed but unused: we ship no
  `test/requirements.txt` and no Python, and our Makefile's exit code and the
  `results.xml` written by `tb.v` decide.
  With `GATES=yes` the template Makefile adds `-DGL_TEST -DFUNCTIONAL
  -DUSE_POWER_PINS -DSIM -DUNIT_DELAY=#1` and compiles the sky130 `primitives.v`
  and `sky130_fd_sc_hd.v` with `gate_level_netlist.v`; the testbench therefore
  connects `VPWR`/`VGND` on the DUT under `ifdef GL_TEST`.

**The wrapper is hand-written, not an HNL netlist.** Building it with the
builder was tried (2026-12-21) and HNLF refuses it: an asynchronous reset pin
must be a function of the non-clock inputs, and a synchronizer drives the
core's reset from a flop. The synchronizer is the one piece outside the proofs.

**Reset synchronizer.** `rst_n` is asynchronous to `clk`, and the core's flops
reset asynchronously, so releasing reset at an arbitrary instant could violate
recovery/removal timing. The wrapper adds a 2-flop synchronizer: both flops
reset asynchronously while `rst_n` is low (so reset asserts at once), their D
chain starts from constant 1, so release reaches the core only on a `clk` edge
(two edges after `rst_n` rises); the core's active-high reset is
`NOT sync_out`. A directed testbench checks asynchronous assertion and
clock-edge-only release.

**ROM operating condition.** The program memory is outside the chip (7.2,
Option B). **Owner decision 2026-12-21: the board drives the clock.** The
board's microcontroller steps `clk` itself (read `uo_out`, set `ui_in`, then
raise `clk`), so the chip never advances before its byte is present. Under this
protocol `gate.rom.latency-zero` holds by construction on the demo board, at the
cost of speed; the board firmware is what enforces it. A latency-tolerant
memory port is a separate brick for later chips (ING05 B16, #22234). With a
free-running clock instead (not the chosen set-up), the board's
microcontroller reads the address on `uo_out` and must present the byte on
`ui_in` before the *next* rising `clk` edge, so the chip is run at a slow clock (info.yaml says `clock_hz: 1000`, provisional;
owner action 7). This is exactly the declared assumption
`gate.rom.latency-zero` (VER18): the byte for `PC` is available in the same
clock as the address. It is a stated, still **open** condition of the
silicon demo, not something the simulation discharges: the testbench's ROM is
combinational, so it satisfies the condition by construction.

**Evidence words.** Package generation is *checked* (`check` byte-compares).
The testbench *tests* eleven programs on the RTL (the nine golden programs and
two `TEST`-pin programs whose expectation comes from the `ingot4-isa` model,
cross-checked on the netlist simulator, because the 4004 oracles tie `TEST` low),
and also the pins `uio_oe`, `uio_out[7]` and `PHASE`; the netlist-to-Verilog step is
*read back and simulated* (hnl-verilog); the gate-level run is *tested* only
once the owner's hardening run has produced a netlist. The package makes no
"proved" claim; the proofs of the core are those of `ingot4-proofs` and cover
the netlist, not this Verilog, the wrapper, or the ROM condition.

### 14.3 Owner actions (cannot be delegated)

1. Create the Tiny Tapeout/GitHub accounts and the project repo.
2. Decide the **final name**. (Decided: Ingot-4. The licence is also decided: MIT.)
3. **Pay the shuttle fee** and accept the programme's terms.
4. Submit the design (final click is the owner's).
5. Optional: a quick legal/naming sanity check (section 2).
6. Re-verify the then-current limits (tile sizes and costs, pin counts,
   shuttle deadlines, allowed clock rates, the exact wrapper port list, the
   template facts above).
7. Owner values. **Filled (owner, 2026-12-25):** `author` is "Adhithya
   Rajasekaran" and `discord` is `""` in `info.yaml`; `LICENSE` stays MIT with
   that name as copyright holder; the top module is `tt_um_adhithyan15_ingot4`
   (renamed from the generic Ingot-4 name; it carries the owner's GitHub
   username, so a clash is very unlikely, but it has not been checked against
   the Tiny Tapeout registry). **Still open:** the real `tiles` count (the
   package says `1x1`, provisional until a hardening run reports the area) and
   the `clock_hz`.
9. Copying the package over a fresh template leaves three template files that
   must be deleted: `src/project.v`, `test/test.py` and `test/requirements.txt`
   (the first would be compiled next to our sources, the others select the
   template's scripted tests).
8. Run the hardening (GDS) action and the gate-level test, and send back the
   area and the result.
10. Watch the escaped net names: the flattened core has identifiers containing
   `#` and `@` (Verilog escaped identifiers). They are untested through
   hardening and the gate-level netlist; if the flow or the gate-level test
   chokes on them, say so.  The board microcontroller steps `clk` itself
   (owner decision 2026-12-21); write the board firmware to that protocol.

Claude's role ends at "a lint-clean, simulated, hardened-in-CI-ready package".

---

## 15. Work items

Revised 2026-12-07. **Tracking lives in GitHub issues (epic #20816), not in
this file**; the PF-046 labels are kept so older references still resolve. All
remaining work is implemented in **Rust** (owner decision, 2026-12-07). The
Python slices PF-046b and PF-046c were implemented earlier
(`python/hardware-vm` `HnlSimulator`, `python/nibble4-netlist`, PRs #20606,
#20607 and its siblings); that lane is **frozen**: it keeps its names, is not
extended, and nothing new depends on it.

| Item | Was | Now (Rust) | Issue |
|---|---|---|---|
| **PF-046a** | this spec | done; revised here with the owner answers | #20795 |
| **PF-046b** | flip-flop primitive + HNL executor | `hardware-vm::hnl` cycle-accurate simulator, with `gate-netlist-format` `flatten()` and rules R8/R9/R10/R13 | #21016, #21017 |
| **PF-046c** | structural netlist builders | `hnl-builder` (block hierarchy #20798) and the six Ingot-4 blocks in `ingot4-netlist`: adder+ALU, registers+accumulator, PC, stack, decoder, fetch/IR/HALTED | #21018, #21019 |
| **PF-046d** | top-level netlist | `ingot4_core` (W=8 and W=12 builds, optional debug peek) | #20797 |
| **PF-046e** | structural Verilog writer | `hnl-verilog`, Verilator lint, Yosys equivalence and `stat` | #20809 |
| **PF-046f** | lock-step harness | `cpu-lockstep` + the golden corpus (G1-G7, U1-U3) | #20807 |
| **PF-046g** | product page, demo, post B16 | unchanged (separate chore; must use the Ingot-4 name) | - |
| **PF-046h** | real hardware (optional) | Tiny Tapeout package `tt_um_adhithyan15_ingot4` (the FPGA profile is W=12; no board chosen); submission is an owner action | #21022 |
| **PF-046i** | Nib backend: loops and comparisons | **done** (PRs #20601, #20602, #20604, #20605, #20608, #20612, #20614, #20616, #20628) | - |
| **PF-046j** | toolchain quirks (Python >= 3.12) | unchanged; applies only to the frozen Python lane | - |

Acceptance criteria are unchanged in spirit and sharper in checks:

- **PF-046b.** A 4-bit counter netlist counts 0..15..0 with reset; the JSON
  round-trip is lossless and re-simulates identically; a two-flop shift
  register moves on the clock edge, not before. At least 95% coverage.
- **PF-046c.** Each block is exhaustively (ALU, decoder) or seeded-randomly
  (registers, PC, stack, at least 10k vectors including 4+ nested calls)
  equivalent to its `intel4004-gatelevel` counterpart; ING00 adds exhaustive
  and SAT/DRAT block proofs with sabotage controls.
- **PF-046d.** After reset, with a Rust ROM model, G1 produces the same
  `(pc, acc, carry, registers)` trace as `intel4004-simulator` at every
  instruction boundary; stack-overflow wrap behaviour matches on a crafted
  4-deep call program.
- **PF-046e.** `verilator --lint-only -Wall` is clean on W=8 and W=12 cores; a
  Verilator testbench reproduces the G1 trace; `yosys synth; stat` reports
  gate and flop counts recorded in this spec (replacing the estimates), with a
  recorded decision on whether the core fits one Tiny Tapeout tile.
- **PF-046f.** G1-G7 and U1-U3 agree three ways. Mismatches are resolved in
  the netlist, never in the oracles. The harness has a mutation test: inject a
  wrong gate, and the harness must fail within the first affected instruction.
- **PF-046h.** The Tiny Tapeout repo passes the template's CI (lint, cocotb,
  harden); the final submission click is the owner's.

---

## 16. Owner questions

The owner answered on **2026-12-07**: all defaults accepted.

| # | Question | Status |
|---|---|---|
| Q1 | Final product name (and the licence)? | **Decided by the owner 2026-12-07:** "Ingot-4", licence **MIT** (for all crates, chips and the Tiny Tapeout package; the Apache-2.0 default is replaced). A trademark check on "Ingot" remains an owner action. |
| Q2 | Confirm Option B (external ROM) as the Tiny Tapeout profile? | **Decided 2026-12-07:** yes, W=8 (the FPGA profile is W=12). |
| Q3 | Debug-peek pin protocol, or a standalone demo ROM? | **Decided 2026-12-07:** peek. |
| Q4 | Ship v1 with Tier B (`NOP`, `CLC`) as specified? | **Decided 2026-12-07:** yes. **Superseded in part by measurement the same day:** `CLC` is now emitted by the compiler (Tier A), `CMC` and `TCC` joined Tier A, `TCS` is no longer emitted (now Tier B), and the new `&` lowering uses `CLB`, `RAL`, `RAR` (Tier A2). v1 is 21 opcodes (section 4.3). **Re-decided 2026-12-07:** the owner chose the full 21-opcode v1 (Tier A 16 + Tier A2 `CLB`/`RAL`/`RAR` + Tier B `NOP`/`TCS`), so every program the Nib compiler accepts runs on Ingot-4. |
| Q5 | Reset the 64 register flops, or accept unspecified power-on registers? | **Decided 2026-12-07:** reset (determinism first; revisit with the Yosys area number). |
| Q6 | Which FPGA board (if any)? | **Decided 2026-12-07:** none yet. |
| Q7 | Schedule PF-046i (Nib backend fixes) before the product page? | **Decided 2026-12-07:** yes. **Done:** the fixes have landed (section 3.3). |

---

## 17. Appendix: what "gate-level, by our own simulator" means here

To avoid a recurring ambiguity, three different things are called "gate
level" in this repo:

1. `intel4004-gatelevel`: a *host-language program* whose arithmetic and
   storage call our gate functions (`full_adder`, `register`). It has no
   netlist; it is an oracle.
2. A **netlist** (`gate-netlist-format`): data - a list of cell instances and
   wires. Ingot-4 is this.
3. A **netlist simulator**: code that evaluates (2) clock by clock. A Python
   one exists (frozen lane); the Rust one is `hardware-vm::hnl` (#21017). Once
   it runs the core, "Ingot-4 on our simulator" and "the oracle" are two
   independent implementations of the same contract, and the lock-step
   harness (`cpu-lockstep`, #20807) is the evidence that they agree.
