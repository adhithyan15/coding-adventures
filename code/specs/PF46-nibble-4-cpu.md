# PF46 - Nibble-4: our own 4-bit CPU, from NAND to Nib to silicon

**Status:** Draft for owner review (backlog row PF-046a, spec only).
**Parent:** PF00 portfolio refresh, section S9 and Appendix C.
**Working name:** "Nibble-4". The name is **provisional** and is the owner's
decision (see section 2).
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
tool could turn into an FPGA bitstream or a chip layout. Nibble-4 is that
CPU: a from-scratch design that executes a small, exactly-measured subset of
the 4004 instruction set, assembled only from our own gate recipes, simulated
gate by gate by our own simulator, running programs that our own Nib compiler
produced, and (as stretch goals) running on an FPGA and fabricated through
Tiny Tapeout. The story we want to be able to tell is:

```
 NAND gate  ->  adder  ->  ALU  ->  Nibble-4 netlist  ->  Nib program runs
   (ours)       (ours)    (ours)        (ours)              (ours)
```

This document is the specification. It contains no implementation. Its job is
to pin down *what* we are building, *which* instructions it must run (taken
from evidence, not from memory), *where* the program memory lives, *how* we
will prove it correct, and *what is missing* on the road (section 11).

---

## 1. Goals and non-goals

### Goals

1. **G1 - A real netlist CPU.** Nibble-4 exists as an HNL netlist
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

- **Product name.** "Nibble-4" is a *working* name chosen so the project does
  not borrow anyone's trademark. It is **provisional**: the owner decides the
  final name before any public page, README, `info.yaml` or tape-out
  metadata uses it. Rename is a find-and-replace on this document and the
  generated module names; nothing structural depends on it. (If the name
  changes, update PF00 S9, the product page B16 and the module prefix
  `nibble4_` together.)
- **Never** call the product "Intel 4004", "i4004" or "MCS-4", and do not use
  Intel logos or die imagery. Saying that Nibble-4 "executes a 4004-compatible
  instruction subset" (an ISA-compatibility statement) is accurate and fine.
- The design is original: we write our own netlist builders from our own gate
  library and use the *public instruction-set description* only as a
  behavioural contract. We do not copy any layout or schematic.
- A quick legal check of the naming/wording is recommended before publishing a
  product page or submitting to a shuttle (owner action, section 14.3).
- **Licence** for the hardware sources: owner decision. Candidates:
  Apache-2.0 (matches most of the repo) or CERN-OHL-P/-W (hardware-specific).
  Tiny Tapeout requires an open-source licence on the submitted design.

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

**Observed mnemonic set (14):** `LDM`, `LD`, `XCH`, `ADD`, `SUB`, `IAC`, `CMA`,
`TCS`, `FIM`, `JCN`, `JUN`, `JMS`, `BBL`, `HLT`.

Observed `JCN` condition codes: `0x4` (jump if ACC == 0) and `0xC` (jump if
ACC != 0) only.

Reachable in the *backend source* but **never produced from Nib source today**:
`SRC`, `RDM`, `WRM` (the `LOAD_BYTE`/`STORE_BYTE` lowering; Nib `static`
variables currently fall back to registers) and `NOP`. The backend also emits
the mnemonic `AND` for the `&` operator, which is **not a 4004 instruction**:
the assembler rejects it (`Unknown mnemonic: 'AND'`), so a program using `&`
fails at the assemble stage.

`HLT` (byte `0x01`) is not a real 4004 opcode; it is a repository-wide
simulator convention (07d) that the Nib `_start` stub ends with. Nibble-4
implements it (section 4.2).

### 3.3 Toolchain defects found while surveying (not fixed here)

These matter because Nibble-4 must be *faithful to the oracles*, and because a
CPU that runs programs "identically" to the oracles will also run them
identically *wrong*. They are logged here, scoped as prerequisite work items
(PF-046i, PF-046j, section 15), and must never be "fixed" inside the CPU.

1. **ADD without carry clear.** `ADD` computes `ACC + Rn + carry`. The backend
   never emits `CLC` before `ADD`, so a carry left over from an earlier
   overflow leaks into the next addition. Reproduced: `15 +% 1` followed by
   `2 +% 3` leaves `6` instead of `5` in the second destination (identically on
   both simulators).
2. **`for` loops never terminate.** `CMP_LT` is lowered to
   `LD a; SUB b; TCS; XCH r`, but `TCS` yields `9 + carry` (9 or 10 - never
   zero), so the following `JCN 0x4` (jump if zero) never exits the loop. The
   backend comment claims `TCS` gives 0 or 10. Reproduced: `for i in 0..5 {}`
   runs until the step limit on both simulators, step for step identically.
3. **`==` has inverted polarity.** `CMP_EQ` lowers to `SUB; CMA; IAC` and
   produces `0` when the operands are equal; `BRANCH_Z` then jumps to the
   *else* arm. Reproduced: `if 3 == 3 {..} else {..}` takes the else arm.
4. **Silently empty constructs.** `while`, `|`, `*`, `!=` and `>` (as probed)
   compile to code with no body. Out of scope here; listed so nobody builds a
   golden program on them.

Consequence for the golden programs (section 10.3): straight-line Nib
programs are trustworthy today; loops and comparisons need PF-046i first. The
*three-way agreement* goal is unaffected (all oracles agree on the buggy
behaviour), but a demo that prints a *wrong* Fibonacci number would be
embarrassing, so PF-046i gates the product page (PF-046g).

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

`Bytes` is the instruction length. `Clocks` is Nibble-4's cost (section 6:
one clock per byte fetched; everything executes in the clock of its last
byte). The real 4004 spends 8 clock phases per byte; Nibble-4 does not copy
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
| 8 | `TCS` | `1111 1001` | `ACC <- 9 + CY`; `CY <- 0` | 1 | 1 | `<` (`CMP_LT`), `for` loops |
| 9 | `FIM Pp,D` | `0010 PPP0`, `DDDD DDDD` | `R(2p) <- D[7:4]`, `R(2p+1) <- D[3:0]` | 2 | 2 | `u8` literals, `LOAD_ADDR` |
| 10 | `JCN C,A` | `0001 CCCC`, `AAAA AAAA` | if cond(C): `PC <- {page, A}` where `page` is the page of the *next* instruction | 2 | 2 | `if`/`else`, `for` (`BRANCH_Z/NZ`) |
| 11 | `JUN A12` | `0100 AAAA`, `AAAA AAAA` | `PC <- A12` | 2 | 2 | `for` back-edge, `if` join (`JUMP`) |
| 12 | `JMS A12` | `0101 AAAA`, `AAAA AAAA` | push (address of next instr); `PC <- A12` | 2 | 2 | every function call (`CALL`, incl. `_start -> main`) |
| 13 | `BBL N` | `1100 NNNN` | pop; `ACC <- N`; `PC <- popped` | 1 | 1 | every `return` (`RET` emits `BBL 0`) |
| 14 | `HLT` | `0000 0001` | stop; `halted <- 1`; `PC` frozen | 1 | 1 | `_start` epilogue after `main` returns |

That is **14 opcodes**. The Nib-observed `JCN` conditions are `0x4` and
`0xC`; Nibble-4 implements the full 4-bit condition field anyway (bits: 3 =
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

### 4.3 Beyond the measured set (decisions)

| Tier | Opcodes | Decision |
|---|---|---|
| **A - core (14)** | table above | **Required in v1.** This is the contract. |
| **B - free riders (2)** | `NOP` (`0x00`), `CLC` (`0xF1`) | **Implement in v1.** `NOP` is the all-zero byte (decodes to "do nothing", also what an unprogrammed ROM reads). `CLC` is needed by the *fix* for defect 3.3-1 (the backend must emit `CLC` before `ADD`); adding it later would force a silicon respin, so it is in from the start. Cost: one decode term. |
| **C - RAM profile (3)** | `SRC`, `RDM`, `WRM` | **Not in v1.** Backend-reachable, never emitted from Nib source. Specified as a later profile if Nib `static` variables are ever lowered to RAM. Adds 64+ flops of RAM and an address register. |
| **D - everything else** | `INC`, `ISZ`, `FIN`, `JIN`, `STC`, `CMC`, `RAL`, `RAR`, `TCC`, `DAC`, `DAA`, `KBP`, `DCL`, `WMP`, `WRR`, `WPM`, `WR0-3`, `RD0-3`, `RDR`, `SBM`, `ADM`, `CLB` | **Out of scope.** Unimplemented opcodes decode as `NOP` (documented, deterministic), so a stray byte never wedges the machine. The lock-step harness treats any golden program containing one as a harness error. |

So **v1 hardware = 14 + 2 = 16 opcodes**; the *measured Nib subset* remains
the 14 of Tier A. The harness reports unused Tier-B opcodes as "implemented,
not yet exercised by any golden program" until a golden program uses them
(PF-046f adds a `CLC` unit program).

`HLT` deviates from silicon 4004 (which has no halt). On Nibble-4 it sets a
`halted` flip-flop that freezes the PC and drives an output pin. It is
behaviourally identical to the oracles' `HLT` (07d).

---

## 5. Architectural state

```
   +------------------------------- Nibble-4 programmer's model ----------------+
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

---

## 6. Microarchitecture

### 6.1 Execution model: one byte per clock

The oracles execute one *instruction* per `step()`. Nibble-4 is a classic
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
 PC:      0x000    0x001    0x002    0x003    0x004 ...
 fetch:   D0       B0       50       05       01        (the 5+7 program: LDM 0; XCH R0; JMS 5; HLT)
 phase:   0        0        0        1        0
 action:  LDM 0    XCH R0   latch    JMS 5    HLT
                            0x50     (2nd byte)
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
gates through the result mux. `XCH` writes `ACC` to `Rn` and `Rn` to `ACC` in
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

---

## 7. Memory and I/O architecture

### 7.1 What programs need

| Need | v1 | Evidence |
|---|---|---|
| Program memory (ROM) | **Yes.** Nib programs: 14 to 58 bytes (5+7: 19 B; Fibonacci unrolled: 44 B). | measured in section 10.3 |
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
  window: more than 4x our largest golden program) the address is exactly the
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

The netlist builders (PF-046c) are *generators*: Python functions that emit
`gate-netlist-format` instances and nets using the same structure as the
existing simulation code, so each block can be compared with its counterpart.

| Nibble-4 block | Recipe to follow (existing code) | Netlist cells | Notes |
|---|---|---|---|
| Full adder, 4-bit ripple adder | `arithmetic/adders.py` (`half_adder`, `full_adder`, `ripple_carry_adder`) | `XOR2`, `AND2`, `OR2` | Reproduce the same gate structure so gate counts line up |
| ALU (add, sub, inc, complement) | `arithmetic/alu.py`, wrapped by `intel4004_gatelevel/alu.py` (`GateALU`) | adder + `XOR2`/`MUX2` operand conditioning | `SUB` = invert B and carry-in |
| D flip-flop, registers | `logic_gates/sequential.py` (`register`, flip-flops) | `DFF_R` (or `DFF` + sync reset logic) | **Needs the DFF primitive (section 11, item 1)** |
| Register file R0-R15 | `intel4004_gatelevel/registers.py` (`RegisterFile`) | 64 `DFF_R`, 4-to-16 decoder, 16:1 mux x 4 | write-enable via `MUX2` feedback |
| Accumulator, carry | `registers.py` (`Accumulator`, `CarryFlag`) | 5 `DFF_R` + write muxes | |
| Program counter + increment | `intel4004_gatelevel/pc.py` | W `DFF_R` + W half-adder chain + `MUX2` | `increment2` is *not* needed (byte-serial fetch) |
| Return stack | `intel4004_gatelevel/stack.py` (`HardwareStack`) | 3W `DFF_R`, 2-bit mod-3 pointer, W-bit `MUX2` read/write select | |
| Decoder | `intel4004_gatelevel/decoder.py` (`decode`) | `AND2/3/4`, `OR2/3/4`, `NOT` | Reduced to the 16 opcodes of 4.2/4.3; unmatched = `NOP` |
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
      oracle 1           (Nibble-4)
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
- "Netlist on `hardware-vm`" requires the sequential primitive and an HNL
  executor (section 11). If PF-046b chooses a dedicated HNL evaluator rather
  than extending `hardware-vm`'s HIR engine, the harness uses that evaluator;
  the spec requirement is "our netlist, executed by our own simulator", not a
  particular class name.
- The harness never edits an oracle. A mismatch is a bug in the netlist (or in
  the compiler), and the fix lands there.

### 10.2 Block-level checks (PF-046c)

Each builder is compared with its `intel4004-gatelevel` counterpart:
exhaustively where the input space allows (ALU: 4+4+1 input bits, all `ADD`
and `SUB` cases for all `CY`; decoder: all 256 bytes), randomly with a fixed
seed elsewhere (register file, PC, stack, with sequences that overflow the
3-level stack on purpose).

### 10.3 Golden programs

Measured on 2026-11-30 (identical final state on both oracles).

| ID | Program | Size | Expected final state | Exercises |
|---|---|---:|---|---|
| **G1** | `fn main() { let a: u4 = 5; let b: u4 = 7; let c: u4 = a +% b; }` | 19 B | `R1=12 R2=5 R3=7 R4=12`, `ACC=0`, halted | `LDM XCH LD ADD JMS BBL HLT` |
| **G2** | Fibonacci, **unrolled** (`f0=0,f1=1,f2=f0+f1 ... f7=f5+f6`) | 44 B | `R2..R9 = 0 1 1 2 3 5 8 13`, `R1=13`, halted | long `LD/ADD/XCH` chains, 2-nibble register use |
| **G3** | Call + return: `fn inc(x: u4) -> u4 { return x +% 1; } fn main() { let y: u4 = inc(5); }` | 26 B | `R1=6 R2=6 R3=5`, halted | nested `JMS`/`BBL`, stack push/pop |
| **G4** | `u8` literal: `let x: u8 = 100; let y: u8 = 27;` | 14 B | `R0=1 R1=11 R2=4 R3=11` | `FIM` |
| **G5** | Branching: `if a == 3 { b = 9; } else { b = 1; }` | 34 B | `R1=1 R2=3 R3=1` (the *wrong* arm, defect 3.3-3, identical on all) | `SUB CMA IAC JCN JUN` |
| **G6 (calc kernel, blocked)** | `fn mul(a: u4) -> u4` looping `r = r +% a` four times, `main` calling `mul(3)` | ~58 B | `R?=12`, halted (**after PF-046i**) | `for` loop: `SUB TCS JCN JUN`, accumulate, return value |
| **G7 (Fibonacci, loop, blocked)** | same Fibonacci as G2 inside a `for` | ~45 B | F(7) after the loop (**after PF-046i**) | loop-carried state |
| **U1** | hand-assembled `CLC; ADD` unit programs | few B | per 07d | Tier-B `CLC`, carry-in cases |

Acceptance for the plan: G1-G5 (and U1) agree three ways; G6/G7 are
specified now so PF-046i has a concrete target and become required once
PF-046i lands. The final state of G1 is verified by the repository's own
`nib-compiler` + both simulators; its hex image is `d0b0500501d5b1a1b2d7b1a1b3a283b1a1b4c0`.

Disassembly of G1, to make the byte-serial walk concrete:

```
 addr  bytes   asm            effect
 000   D0      LDM 0
 001   B0      XCH R0         R0 = 0
 002   50 05   JMS 0x005      push 0x004; PC = 5
 004   01      HLT            (reached after main returns)
 005   D5      LDM 5          _fn_main
 006   B1      XCH R1
 007   A1      LD  R1
 008   B2      XCH R2         a = 5
 009   D7      LDM 7
 00A   B1      XCH R1
 00B   A1      LD  R1
 00C   B3      XCH R3         b = 7
 00D   A2      LD  R2
 00E   83      ADD R3         ACC = 12
 00F   B1      XCH R1
 010   A1      LD  R1
 011   B4      XCH R4         c = 12
 012   C0      BBL 0          pop 0x004; ACC = 0
```

---

## 11. The critical path

Nothing in sections 4-10 can be demonstrated until the toolchain can express
a **clocked** netlist. The honest status, verified in the source (2026-11-30):

| # | Gap | Evidence | Needed for |
|---|---|---|---|
| **1** | **No executable flip-flop.** HNL *names* `DFF/DFF_R` (cells.py), tech-mapping *maps* them, HIR has edge-sensitivity types - but there is no code that *simulates* a clocked cell. `hardware-vm` v0.1 evaluates `ContAssign` only; behavioural processes are documented as v0.2. | `hardware_vm/vm.py` docstring | everything: CPU state is flops |
| **2** | **No HNL executor.** `hardware-vm` consumes HIR, not HNL; our generated CPU is naturally an HNL netlist. | `HardwareVM.__init__(hir)` | three-way harness |
| **3** | **`synthesis` and `hdl-elaboration` are combinational only.** No flip-flop inference, no `always` handling. | `synthesis/synth.py`; `PF00 Appendix C` | only matters if we *write* the CPU in Verilog; our plan generates HNL directly, so this is **not** on the critical path |
| **4** | **No HNL -> structural Verilog writer.** `real-fpga-export` writes Verilog from HIR only. | `verilog_writer.py` | Verilator lint, Yosys, FPGA, TT |
| **5** | Stack/regs/pc recipes exist only as simulation code, not as netlist builders. | section 9 | PF-046c/d |
| **6** | Nib backend defects (3.3) | section 3.3 | golden G6/G7, demo credibility |
| **7** | Real `sky130_fd_sc_hd` cell data; our `standard-cell-library`/`sky130-pdk` are teaching subsets | PF00 App. C | only for our *own* P&R; irrelevant if TT's flow does the physical work |

So the dependency order is: **(1) DFF primitive and its simulation** ->
(2) HNL executor -> (5) block builders -> top-level -> (4) Verilog writer ->
external oracles -> FPGA/TT. Item 3 is deliberately avoided by generating the
netlist structurally.

---

## 12. External oracles

Our simulators check each other; external tools check *us*:

- **Verilator** (installed locally): `verilator --lint-only -Wall` on the
  structural Verilog from PF-046e must be clean (the writer has to produce
  legal, lint-clean Verilog, including no unintended latches or width
  mismatches). Stretch: a Verilator C++ testbench replays golden programs and
  its trace is compared to the harness trace (a fourth vote).
- **Yosys** (*not installed locally today*): `read_verilog; synth -top
  nibble4_core; stat` reports a **real gate/cell count and flop count**, which
  replaces our estimates (sections 5, 7.2). Also `equiv`-style miter checks
  against a second independently generated netlist are possible later.
- **iverilog / nextpnr / icepack**: not installed; needed for sections 13-14.

Toolchain setup (installing yosys, nextpnr, an iCE40 programmer) is a
local-machine action tracked in PF-046e/PF-046h, not part of this spec PR.

---

## 13. FPGA path

```
 Nibble-4 netlist (HNL JSON)
        |  PF-046e: HNL -> structural Verilog writer
        v
 nibble4_core.v  (+ fpga_top.v: ROM from Nib hex via $readmemh, clock divider, pin map)
        |  yosys  synth_ice40  -top fpga_top
        v
 nextpnr-ice40 --<device> --package <pkg> --pcf nibble4.pcf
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
 HNL -> structural Verilog (PF-046e)  +  tt_um_<name> wrapper (pin map 7.3)
   -> project repo from the Tiny Tapeout template: src/*.v, info.yaml, docs/info.md
   -> GitHub Actions: lint, simulate (cocotb), harden with OpenLane/LibreLane on sky130
   -> shuttle submission
```

### 14.2 What we supply

`src/` Verilog (core + wrapper), `info.yaml` (title, author, description, pin
descriptions per 7.3, clock rate, tile count), `docs/info.md` (how it works:
this spec condensed), a cocotb test replaying G1-G5, and a LICENSE.

### 14.3 Owner actions (cannot be delegated)

1. Create the Tiny Tapeout/GitHub accounts and the project repo.
2. Decide the **final name** and **licence** (Apache-2.0 or CERN-OHL-P/-W).
3. **Pay the shuttle fee** and accept the programme's terms.
4. Submit the design (final click is the owner's).
5. Optional: a quick legal/naming sanity check (section 2).
6. Re-verify the then-current limits (tile sizes and costs, pin counts,
   shuttle deadlines, allowed clock rates, the exact wrapper port list).

Claude's role ends at "a lint-clean, simulated, hardened-in-CI-ready package".

---

## 15. Work items

Each item is one PR (spec/tests/implementation/changelog per repo rules).
Order is a dependency order; sizes are rough.

**PF-046a - this spec.** Done when reviewed by the owner; open questions
(section 16) answered or deferred.

**PF-046b - flip-flop primitive (critical path).**
- Add a clocked cell to the execution stack: HNL `DFF_R` (D, CLK, R; async
  active-high reset per `gate-netlist-format`) with an executable model, and an
  **HNL executor** able to evaluate a netlist cycle by cycle (extend
  `hardware-vm` with an HNL front end, or a sibling `hnl-simulator`; decision
  recorded in the PR). Include HIR `Process`/`posedge` support only if cheap.
- Acceptance: (1) a 4-bit counter netlist (4 `DFF_R` + incrementer) counts
  0..15..0 over 20 clocks with reset; (2) JSON round-trip
  (`Netlist.to_json_str` -> `from_json_str`) of the counter is lossless and
  re-simulates identically; (3) two-flop shift register propagates on the clock
  edge, not before (a race/ordering test); (4) >=95% coverage; spec updates for
  `gate-netlist-format` and `hardware-vm` call out the delta.

**PF-046c - structural netlist builders** (split into 2-3 PRs, "c1 adder+ALU",
"c2 registers+accumulator+PC", "c3 stack+decoder").
- One generator per block (section 9), parametric in `W`.
- Acceptance: each block is exhaustively (ALU, decoder) or seeded-randomly
  (registers, PC, stack, >=10k vectors incl. 4+ nested calls) equivalent to
  its `intel4004-gatelevel` counterpart under the PF-046b executor; gate/flop
  counts printed.

**PF-046d - top-level netlist.**
- Compose blocks into `nibble4_core` (+ fetch phase, IR, HALTED), W=8 and
  W=12 builds, optional debug peek.
- Acceptance: after reset, with a Python-side ROM model, G1 produces the same
  `(pc, acc, carry, registers)` trace as `intel4004-simulator` at every
  instruction boundary; stack-overflow wrap behaviour matches on a crafted
  4-deep call program.

**PF-046e - structural Verilog writer.**
- HNL -> Verilog, one module per HNL module, cell-level (no behavioural
  shortcuts), deterministic output.
- Acceptance: `verilator --lint-only -Wall` clean on W=8 and W=12 cores; a
  Verilator testbench reproduces the G1 trace; `yosys synth; stat` (after the
  tool is installed) reports gate and flop counts recorded in the spec
  (replacing the estimates); a recorded decision on whether the core fits one
  Tiny Tapeout tile.

**PF-046f - lock-step harness.**
- Nib -> hex -> three runs -> normalised traces -> first-divergence report.
  Golden corpus in the repo (source, hex, expected final state).
- Acceptance: G1-G5 and U1 agree three ways (G6/G7 once PF-046i is merged).
  Mismatches are resolved in the netlist, never the oracles; the harness has a
  mutation test (inject a wrong gate, harness must fail within the first
  affected instruction).

**PF-046g - product page, demo, post B16.**
- Interactive page: pick a golden program, step the netlist, watch registers
  and the datapath light up, with honest copy (naming, section 2; the "ROM is
  external" caveat).
- Acceptance: demo runs from checked-in artefacts; page claims match this spec.

**PF-046h - real hardware (optional).**
- FPGA build (section 13) then Tiny Tapeout package (section 14).
- Acceptance: FPGA runs G1-G5 with LED/pin-observable results; TT repo passes
  the template's CI (lint, cocotb, harden) - the submission click remains the
  owner's.

**PF-046i - Nib backend: loops and comparisons (prerequisite for G5-G7
meaning and for B16).** Fix defects 3.3-2 and 3.3-3; add `CLC` before `ADD`
(3.3-1); make `&` either lowered or rejected with a clear error. Acceptance:
`for i in 0..5` halts with the loop body run five times on both oracles;
`if 3 == 3` takes the then arm; the stale-carry example yields 5; each change
has a regression test in `ir-to-intel-4004-compiler` and an end-to-end test in
`nib-compiler`. **Owned by the Nib backend, not by Nibble-4.**

**PF-046j - toolchain quirks.** Record the Python >= 3.12 requirement for the
Nib toolchain (and that the system default `python3` may be older) in
`quirks.d/`; make `nib-compiler` fail with a clear message on older Pythons.

---

## 16. Open questions for the owner

| # | Question | Default if unanswered |
|---|---|---|
| Q1 | Final product name (and the licence)? | "Nibble-4", Apache-2.0 |
| Q2 | Confirm Option B (external ROM) as the Tiny Tapeout profile? | yes, W=8 |
| Q3 | Is a debug-peek pin protocol acceptable, or do we spend one more tile on a standalone demo ROM? | peek |
| Q4 | Ship v1 with Tier B (`NOP`, `CLC`) as specified? | yes |
| Q5 | Reset the 64 register flops (bigger cells, deterministic) or accept unspecified power-on registers (smaller, programs must initialise)? | reset (determinism first; revisit with the Yosys area number) |
| Q6 | Which FPGA board (if any) should the FPGA profile target? | none until PF-046h |
| Q7 | OK to schedule PF-046i (Nib backend fixes) before the product page? | yes |

---

## 17. Appendix: what "gate-level, by our own simulator" means here

To avoid a recurring ambiguity, three different things are called "gate
level" in this repo:

1. `intel4004-gatelevel`: a *host-language program* whose arithmetic and
   storage call our gate functions (`full_adder`, `register`). It has no
   netlist; it is an oracle.
2. A **netlist** (`gate-netlist-format`): data - a list of cell instances and
   wires. Nibble-4 is this.
3. A **netlist simulator**: code that evaluates (2) clock by clock, which does
   not exist yet (PF-046b). Once it does, "Nibble-4 on our simulator" and
   "the oracle" are two independent implementations of the same contract, and
   the lock-step harness is the proof that they agree.
