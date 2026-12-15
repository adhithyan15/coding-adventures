# ING04 - Ingot-4004: a fully 4004-compatible CPU, built from reusable validated bricks

**Status:** Draft for owner review. Spec only: no implementation code, no new crates.
**Parent:** ING00 (the family and the chip contract), ING01 (section 4 bricks, section 5
microcontrollers), PF46 (Ingot-4, the 21-opcode subset this chip grows from), PF46d
(its top level), VER18 (hardware proofs), 07d and 07d2 (the two 4004 oracles).
**Working name:** **Ingot-4004** (owner direction). Earlier working name "Ingot-4C" is retired.
The trademark position of "4004" in a product name is an **owner check** (section 14, Q1);
PF46 section 2 and ING00 section 1 bar "Intel 4004", "i4004" and "MCS-4" as product names,
and this spec uses them only to describe the *instruction set* ("executes the 4004
instruction set") and the *historical bus* ("an MCS-4-style bus").
**Tracking:** GitHub issues, not this file.
**Verified against:** the repository at `origin/main` 8c0683c5d06 (2026-12-15), by reading the
Rust sources and by running both oracles on small probe programs (section 3).

---

## 0. The one-paragraph version

Ingot-4 (PF46) runs 21 opcodes: 20 real 4004 instructions of the 46, plus the repository's `HLT`
convention. Ingot-4004 is the chip that runs **all 46**, with architectural effects identical to
the two Rust 4004 oracles, and it is built as a **composition of separately validated bricks**,
not as one big netlist. The CPU core keeps its registers, ALU, program counter and return stack;
everything the 4004 family keeps *outside* the CPU (program ROM, data RAM, the I/O ports, the shift
register) becomes a brick behind one small inner interface. The historical 4-bit multiplexed bus is
then only an *adapter* over that interface. The same ROM, RAM and port bricks later serve a first
microcontroller (Ingot-4M, section 11), Ingot-8, Ingot-8M and the GPU branch.

```
                      Ingot-4004 core  (the only new "chip" logic)
   program ROM  <--cut--  fetch / decode / PC / stack / R0..R15 / ACC / CY / ALU+BCD+KBP
   (rom-cut)                                   |
                                               |  cbus4   (inner interface, section 5)
            +----------------+-----------------+---------------+------------------+
            |                |                 |               |                  |
        rom4001          ram4002 x N       port-latch        shift4003        (anything else
     ROM + 4-bit I/O   4 regs x (16+4)    4-bit out/in      10-bit shift       that speaks cbus4)
         port          + 4-bit out port
            \________________ Level 2 (later): an MCS-4 serial bus adapter sits ______________/
                              between the core's cbus4 and real or emulated 4001/4002/4003
```

This document does the gap analysis (sections 3 and 4), the brick decomposition (sections 5 and 6),
the state, area and pin budgets (sections 7 to 9), the verification plan (section 10), the first
planned microcontroller Ingot-4M (section 11), the software story (section 12), the slice plan, **bricks
first** (section 13), and the owner questions (section 14).

---

## 1. What "4004-compatible" means here

The repository already contains two independent implementations of the 4004 instruction set,
`intel4004-simulator` (behavioural, spec 07d) and `intel4004-gatelevel` (spec 07d2). They are *our*
definition of the 4004. The owner's floor is therefore: **every instruction behaves as the oracles
say**. Where the oracles disagree with each other, or from what we can establish about published
silicon behaviour, that is an *oracle finding* (section 3) and is resolved by an owner decision, not
silently.

| Level | Name | What it promises | Who judges it |
|---|---|---|---|
| **1** | ISA-compatible | All 46 instructions, oracle-identical architectural state after every instruction. Programs assembled with `intel-4004-assembler` run unmodified. Our own simple interface: byte-wide ROM answered in the same clock (as Ingot-4), RAM and ports as bricks behind `cbus4` | both Rust oracles, lock-step (section 10) |
| **2** | Bus/pin-compatible | The core's `cbus4` is serialised onto an MCS-4-style bus: `D0-D3`, `SYNC`, `CM-ROM`, `CM-RAM0-3`, `TEST`, `RESET`, the 8-clock machine cycle (`A1 A2 A3 M1 M2 X1 X2 X3`). Protocol-compatible with 4001/4002/4003-style parts or emulations of them | a *new* reference model of the bus (no oracle exists today), plus the Level 1 oracles through the adapter |
| **3** | Cycle-accurate | Instruction timing in clock periods equals the real part (8 per machine cycle; 1 or 2 cycles per instruction) | nothing in the repo; needs a cycle table from external documentation |

**Recommendation: build Level 1 first, as the floor, and design it so Level 2 is purely additive.**
Reasons:

1. Level 1 has two oracles that can judge it. Level 2 has none in the repo; it needs a new reference
   model written from external documentation we do not have in the tree.
2. Level 2 needs Level 1's core unchanged: the bus adapter wraps the core, it does not replace it.
   Level 1 is a prerequisite, not an alternative.
3. The brick interface `cbus4` (section 5) is deliberately the *parallel form of the MCS-4 bus*, so
   Level 2 is a serialiser plus a protocol monitor, not a redesign. We pay for the design decision
   now and for the adapter later.
4. Level 3 is not recommended at all yet: no oracle, no cycle table in the repo, and no software in
   our stack depends on timing.

Two honesty notes. First, Level 2 does **not** mean our chip can be plugged into a vintage board:
the original parts are PMOS devices with voltage levels our CMOS pads cannot drive or tolerate.
"Compatible" there means *protocol*-compatible with ROM/RAM/port parts we build or emulate (an
RP2040 or FPGA on the Tiny Tapeout demo board). Second, no claim stronger than `checked` is made for
any hardware (ING00 section 3.1).

---

## 2. What exists today (inventory, by path)

| Item | Path | What it is, as verified from source |
|---|---|---|
| Behavioural oracle | `code/packages/rust/intel4004-simulator/src/lib.rs` | All 46 instructions plus `HLT`; RAM 4x4x16 main, 4x4x4 status, 4 output latches, one ROM-port latch (`Intel4004State`) |
| Gate-level oracle | `code/packages/rust/intel4004-gatelevel/src/{cpu,decoder,ram,pc,stack,registers,gate_alu}.rs` | Same instruction set through gate functions; 1,428 flops (`FLIP_FLOP_COUNT`) |
| Assembler | `code/packages/rust/intel-4004-assembler/src/lib.rs` | Two-pass; **15 of the 16 `0xE_` I/O and RAM mnemonics are missing** (finding F14) |
| Packager | `code/packages/rust/intel-4004-packager/src/lib.rs` | Intel HEX encode/decode |
| Encoder / backend | `code/packages/rust/intel4004-encoder`, `intel4004-backend` | Encodes `LDM LD ADD XCH CLC FIM SRC WRM RDM WR_n RD_n DCL JUN`; backend lowers module globals to `DCL/FIM/SRC + WRM/RDM or WR0..3/RD0..3` |
| Ingot-4 blocks and top | `code/packages/rust/ingot4-netlist/src/{alu,acc,regs,pc,stack,decoder,top,topsim}.rs` | Six blocks plus top (PF46d); `build_top(width)` for W=8, 12 |
| Ingot-4 ISA step model | `code/packages/rust/ingot4-isa/src/{step,state,concrete,symbolic,defect,oracle}.rs` | `step(state, byte0, byte1, test)` over `BvDomain`; 21 opcodes (163 defined first bytes) |
| Netlist kit | `code/packages/rust/hnl-builder` (`builder.rs`, `datapath/{arith,select,seq}.rs`) | `ripple_adder`, `incrementer`, `decrementer`, `subtractor`, `is_zero`, `equals_const`, `mux_tree`, `decoder`, `register`, `regfile`, `up_counter`, `stack`, each in inline/module/instance forms |
| Simulator | `code/packages/rust/hardware-vm/src/hnl.rs` | Cycle-accurate HNL simulator |
| AIG / proofs | `code/packages/rust/hnl-aig`, `hw-proof` | AIG import with flop cut; `comb-equiv`, `step-equiv`, `reset`, `invariant`, `refine` claims with DRAT-checked certificates and mutation controls |
| Lock-step | `code/packages/rust/cpu-lockstep` (`state.rs`, `adapters.rs`, `runner.rs`, `mutation.rs`) | Trace tuple has **no RAM, port, bank or SRC state** (finding F16) |
| Oracles for the netlist | `code/packages/rust/ingot4-oracles` | Netlist oracle, stimulus, mutants |
| Verilog | `code/packages/rust/hnl-verilog` | HNL to structural Verilog |
| Programs | `code/programs/rust/ingot4-proofs`, `code/programs/rust/ingot4-golden` | Proofs program with receipts; golden corpus generator/checker; fixtures under `code/specs/data/ingot4/golden/` |

**Not found anywhere in the tree** (searched for brick claims, `isa-table`, `sram`, `ram-model`,
`brick`): the brick-claim receipt format, `isa-table`, `sram-port`, `ram-model`, `port-model`,
`rom-cut` as a named brick. ING01 proposes them in text; nothing implements them. ROM today is a
slice handed to `TopCpu` in `ingot4-netlist/src/topsim.rs`, not a brick.

---

## 3. The oracle-fidelity audit

This is the most important section. A CPU that matches the oracles will match their mistakes, so
before designing anything we read both oracles instruction by instruction and then **ran both on
probe programs** (a scratch crate, not committed, depending on both oracles by path).

**What we can establish from the repo and what we cannot.** The repo contains no copy of the MCS-4
data sheet or user manual. Where this section says "published behaviour", it is from the author's
general knowledge of that documentation and is **listed as an owner check**, never as a fact.

### 3.1 Agreements (verified by reading both sources; these define "compatible")

| Area | What both oracles do |
|---|---|
| `ADD`, `SUB`, `ADM`, `SBM` | `ADD`: `{CY,ACC} <- ACC + Rn + CY`. `SUB`/`SBM`: `ACC + ~x + ~CY`, `CY = carry out` (1 means no borrow) |
| `INC`, `ISZ` | `INC` leaves `CY` untouched; `ISZ` increments, branches if the result is non-zero, target `((address+2) & 0xF00) | operand` |
| `IAC`, `DAC` | `IAC`: `CY` = carry out. `DAC`: `ACC-1`, `CY = 1` iff `ACC != 0` (no borrow) |
| `TCS` | `ACC <- CY ? 10 : 9; CY <- 0` |
| `STC`, `CMC`, `CLC`, `CLB`, `CMA`, `TCC` | as PF46 section 4.2 |
| `DAA` | if `ACC > 9` or `CY`: `ACC <- (ACC + 6) & 0xF`, `CY` set if that overflowed, otherwise `CY` **unchanged** (never cleared) |
| `KBP` | `0->0, 1->1, 2->2, 4->3, 8->4, anything else -> 15` |
| `RAL`, `RAR` | rotate through carry |
| `JCN` | 4-bit condition, tests OR-ed, bit 3 inverts the OR; `C=0x8` therefore always jumps; target page is that of the address *after* the instruction (`(address+2) & 0xF00`) |
| `JMS`/`BBL` | push `address+2` (12 bits), circular 3-slot stack, no overflow or underflow detection; both oracles number slots identically (PF46d section 10.1 maps the netlist onto it) |
| Illegal bytes | `0x02..=0x0F`, `0xFE`, `0xFF` are an error in both (`UnknownOpcode`) |
| `WPM` | a one-byte no-op in both |
| Reset | everything zero, including RAM, status, output latches, port latch |

### 3.2 Findings (disagreements and gaps)

Each finding is marked **V** (verified by running both oracles), **S** (verified by reading source),
or **X** (needs external documentation: owner check).

| # | Finding | Evidence | Status |
|---|---|---|---|
| **F1** | **`FIN` and `JIN` on the last byte of a page: the oracles disagree.** `FIN` at `0x0FF` with `P0=0x10`: behavioural reads `ROM[0x110]`, gate-level reads `ROM[0x010]`. `JIN` at `0x0FF` with `P1=0x20`: behavioural jumps to `0x120`, gate-level to `0x020`. Cause: the behavioural `step()` increments `pc` before `execute`, so `self.pc & 0xF00` is the page of the *next* byte; the gate-level `exec` reads `pc` before incrementing, so it is the instruction's own page. (`intel4004-simulator/src/lib.rs`, arms `0x3`; `intel4004-gatelevel/src/cpu.rs`, `is_fin` and `is_jin`.) 07d2 says it differentially tests all 256 first bytes; evidently none at a page end. The 07d text ("`PC & 0xF00`") does not say which `PC`. | V | Open: **owner check X1**. My recollection of the published manual is that the next page is used when the instruction is the last byte of a page, which is the behavioural oracle's reading and what a netlist gets naturally (PC has already advanced when `FIN`/`JIN` execute). Until decided, the corpus tags these programs `oracle-disagreement` |
| **F2** | **`SRC` drops the chip-select bits.** Both take only bits `[5:4]` (register) and `[3:0]` (character) of the pair; bits `[7:6]` are discarded. The oracles therefore model 4 RAM banks of **one** 4002-equivalent each (1,296 flops: 4 x 324), not 4 banks x 4 chips. | S (both `src` arms) | **X2**: published 4002 addressing uses `[7:6]` as the chip within the bank. 07d states "4 banks x 4 registers x 20 nibbles = 320 nibbles" as the model, so the repo's own spec says this on purpose; but it is a strict subset of the real address space |
| **F3** | **`WMP` writes a per-bank output latch** (`ram_output[bank]`), not a per-chip one. Consequence of F2 | S | follows F2 |
| **F4** | **`WRR`/`RDR` use one 4-bit latch**; the ROM chip number (high nibble of the `SRC` pair) is ignored, and **`RDR` returns what `WRR` last wrote** (loop-back). On a real system `RDR` reads the port's *input pins*. Verified: `LDM 7; WRR; CLB; RDR` leaves `ACC=7` in both | V | The loop-back is an oracle convention. Level 1 must treat the port as an *environment* (section 5): the lock-step adapter models the loop-back, a deployed chip attaches pins. **X3** |
| **F5** | **`DCL` aliases `ACC` 4..7 to banks 0..3** (`ACC & 7`, then `& 3` if above 3). Verified: `LDM 4; DCL` leaves bank 0 in both. | V | **X4**: published DCL codes select *command lines*; I recall code 4 selecting `CM-RAM3`, not bank 0. Both oracles agree with each other, so Level 1 follows them; Level 2 needs the real mapping. The core therefore stores **3 bits** and decodes in one replaceable place |
| **F6** | **`JCN` TEST bit: both oracles tie the pin to "not asserted"**; `C=0x1` never jumps, `C=0x9` always jumps (verified). PF46 section 4.2 defines Ingot-4's `TEST` as **active high**; published silicon fires the condition when the pin is **low**. | V + X | **X5**: polarity for the compatible chip. Recommendation: a one-gate polarity parameter on the core (`test_active_low`), default matching the published part, lock-step ties the pin to the value that means "not asserted" |
| **F7** | `WPM` is a no-op in both. It exists for program-RAM systems (4008/4009 era) | S | owner check only if program RAM is ever wanted; Level 1 keeps the no-op |
| **F8** | **PC wrap.** Behavioural: no wrap; a fetch at `pc >= memory.len()` is an `AddressOutOfRange` error. Gate-level: 12-bit wrap. Already recorded in PF46 section 10.1 | S | corpus stays below 4 KiB and does not run off the end |
| **F9** | `0x01 HLT` is a repository convention, not a 4004 opcode; the 07d header comment says so. `0x02..=0x0F`, `0xFE`, `0xFF` are rejected by the oracles; silicon behaviour for them is unspecified in what we can establish | S | **X6**; section 4.4 |
| **F10** | `intel4004-encoder` documents `JUN 0x000` as a halt "every 4004 simulator recognises". Neither does: `Intel4004Simulator::run` stops only when `self.halted` (set by `0x01`), and the gate-level one likewise. A program ending in `HALT_LOOP` runs to the step limit. | S | documentation bug, not a CPU bug; the backend's `ret` lowering needs `HLT` or a step limit |
| **F11** | RAM is 4 x (4 regs x (16 main + 4 status)) nibbles with 4 output latches, 07d/07d2 | S | consistent with F2 |
| **F12** | Both oracles read an out-of-range ROM index as an error (behavioural) or the 4096-byte array (gate-level); unprogrammed bytes read `0x00` = `NOP` in both loaders | S | matches the ROM contract of PF46d section 2 |
| **F13** | Stack pointer conventions differ between oracles' internals but not in behaviour; the existing normaliser handles it | S | none |
| **F14** | **Assembler gaps.** `intel-4004-assembler` encodes `WRM` but none of `WMP WRR WPM WR0 WR1 WR2 WR3 SBM RDM RDR ADM RD0 RD1 RD2 RD3` (15 mnemonics; grep count of those names in the source is 0). `intel4004-encoder` has constants for `RDM`, `WR_STATUS`, `RD_STATUS` only | V | slice A1 (section 13) |
| **F15** | **`ISZ` target is not page-checked** by the assembler (`JCN` is). An `ISZ` whose label is on another page silently jumps to the wrong place | S | slice A1 adds the check |
| **F16** | **The lock-step trace tuple has no RAM, status, port, bank or SRC state** (`cpu-lockstep/src/state.rs`: `pc, mnemonic, acc, carry, r0..r15, stack_ptr, stack0..2, halted`). A RAM bug would be invisible to it. | S | slice C2 extends the tuple |

**Where the oracles cannot vote.** F1 (two oracles disagree), F5/F6 (both agree with each other, and
silicon may differ), F2 to F4 (both agree, a strict subset or convention). The corpus marks each
affected program with a tag, and the harness reports `agree`, `oracle-disagreement` or
`oracle-vs-published` instead of a bare pass. No program tagged `oracle-disagreement` counts toward
the three-way agreement claim until the owner decides which side is correct and the *oracle crates*
are fixed in their own PR (PF46's rule "never edit an oracle to make a netlist pass" is about the
netlist PR; a correction decided by the owner for a documented bug is a separate, reviewed PR).

---

## 4. The gap table: Ingot-4 v1 versus the full instruction set

Ingot-4 v1 implements 21 opcodes: 20 of the 46 real instructions (`NOP JCN FIM JUN JMS ADD SUB LD
XCH BBL LDM CLB CLC IAC CMC CMA RAL RAR TCC TCS`) plus `HLT`. **26 real instructions are missing.**
`W` is the program-counter width; the architectural width is 12.

### 4.1 Tier K1: pure core, no memory (7 instructions)

| Instr | Encoding | Bytes | Semantics (oracle) | Datapath / decoder / state it needs |
|---|---|---:|---|---|
| `INC Rn` | `0110 RRRR` | 1 | `Rn <- Rn+1 mod 16`; `CY` unchanged | a 4-bit incrementer on the register read port, a third source on the register write-data mux; one decode term. The ALU cannot do it (its A input is `ACC`) |
| `ISZ Rn,A` | `0111 RRRR`, `AAAA AAAA` | 2 | `Rn <- Rn+1`; if result != 0, `PC <- {page of next instr, A}` | the same incrementer, a 4-input zero detect, the `JCN` target path, a write in the second clock. Page rule = `JCN` |
| `JIN Pp` | `0011 PPP1` | 1 | `PC <- {page, Rp:Rp+1}` | PC load from the register pair; page is `PC.next`'s (F1) |
| `STC` | `1111 1010` | 1 | `CY <- 1` | a constant into the carry write mux |
| `DAC` | `1111 1000` | 1 | see 3.1 | an ALU op: `ACC + 1111`, `CY = carry out`; reuses the adder (like `TCS` forces `1001`) |
| `DAA` | `1111 1011` | 1 | see 3.1 | an ALU op: B = `0110` when `ACC>9 or CY`, else `0000`; `CY <- CY OR carry-out`; needs `ACC>9` detect (3 gates) |
| `KBP` | `1111 1100` | 1 | see 3.1 | a 4-in, 3-out priority/one-hot encode with an error code: about 12 gates, a new result-mux source |

Encoding note for the ALU: PF46 section 6.4 defines ALU op codes 13 to 15 as "reserved, behave as
`HOLD`", and the decoder and ALU proofs rely on that. K1 needs four new result behaviours (`DAC`,
`DAA`, `KBP`, `STC`). Either the op field widens to 5 bits or `STC` becomes a carry-write control.
**Either way the Ingot-4 decoder proof (all 256 bytes) and ALU proof (`domain: full`) are redone**
for the new blocks; this is why Ingot-4004 gets sibling crates rather than an in-place edit (section
6.3).

### 4.2 Tier K2: a second ROM read (1 instruction)

| Instr | Encoding | Bytes | Semantics | Needs |
|---|---|---:|---|---|
| `FIN Pp` | `0011 PPP0` | 1 | `Pp <- ROM[{page, R0:R1}]` | the **one-byte-per-clock fetch model does not cover it as is**. PF46d section 4.1 has two phases and `rom_addr = PC` always. `FIN` needs a *third* clock-kind: clock 1 reads the opcode (PC advances), clock 2 drives `rom_addr = {PC[W-1:8], R0, R1}` (PC held) and writes the byte to the pair through the two `FIM` write ports. Cost: `rom_addr` becomes a W-bit 2:1 mux (12 `MUX2`), a 1-bit extra state (`phase` becomes `{0, 1, 2}`), the `FIM` write path reused, PC enable gated in clock 2. The ROM port's contract (answers in the same clock) already allows it. Because `PC` has advanced when clock 2 uses its page, the natural netlist behaviour is the **behavioural oracle's** reading of F1 |

### 4.3 Tier K3: memory and ports (18 instructions)

All of these talk to bricks over `cbus4` (section 5); the core holds only the `DCL` latch.

| Instr | Encoding | Bytes | Semantics | Core needs |
|---|---|---:|---|---|
| `SRC Pp` | `0010 PPP1` | 1 | send the 8-bit pair as an address to RAM/ROM bricks | `src_strobe` plus the pair byte on `cbus4`; bricks latch it. Shares `FIM`'s `0x2_` row (odd = `SRC`; today decodes as `NOP`) |
| `DCL` | `1111 1101` | 1 | select the RAM command lines from `ACC` | a 3-bit latch (section 7); decode to `cm_ram[3:0]` in one place (F5) |
| `WRM` `E0` | | 1 | main char `<- ACC` | `cbus4` write strobe |
| `RDM` `E9` | | 1 | `ACC <- main char` | `cbus4_rdata` into the ALU B-mux (`PASS_B`) |
| `WR0-WR3` `E4-E7` | | 1 | status char n `<- ACC` | as `WRM`, `opa` carries n |
| `RD0-RD3` `EC-EF` | | 1 | `ACC <- status char n` | as `RDM` |
| `ADM` `EB` | | 1 | `ACC <- ACC + main + CY` | ALU `ADD` with B = `rdata` |
| `SBM` `E8` | | 1 | `ACC <- ACC + ~main + ~CY` | ALU `SUB` with B = `rdata` |
| `WMP` `E1` | | 1 | RAM output port `<- ACC` | strobe, `cm_ram` selected |
| `WRR` `E2` | | 1 | ROM port `<- ACC` | `cm_rom` strobe |
| `RDR` `EA` | | 1 | `ACC <- ROM port` | `rdata` |
| `WPM` `E3` | | 1 | no-op (F7) | decode term only; `cbus4` may expose a strobe for future program-RAM bricks |

Instruction count check: 7 + 1 + 18 = 26 (SRC, DCL, WRM, RDM, WR0-3 (4), RD0-3 (4), ADM, SBM, WMP,
WRR, RDR, WPM = 18). Total 20 + 26 = 46.

### 4.4 `HLT`, `0x01`, and the illegal bytes (compatible mode)

- **`HLT` stays, as a profile parameter `hlt_enable`.** Level 1 is judged by oracles that define
  `0x01` as halt and by 4004 programs assembled with `HLT` (the Nib `_start` stub ends with it), so
  the oracle-compatible profile has it **on**. With it off, `0x01` decodes as `NOP` like other
  unspecified bytes. Q3 asks the owner whether the TT die ships with it on.
- **`0x02..=0x0F`, `0xFE`, `0xFF` stay one-byte `NOP`** (PF46 section 4.3 Tier D rule), checked
  against the ISA model, not by oracle vote (the oracles error). Real silicon behaviour for these is
  unspecified in what we can establish (X6).
- The 12-bit PC, the 3-slot circular stack and the `JCN`/`ISZ`/`FIN`/`JIN` page rules are those of
  section 3.1, with F1 pending.

---

## 5. The architecture: a small core and bricks behind `cbus4`

### 5.1 Why bricks (ING01 section 4.1)

A brick is a builder, a reference model, a Warrant contract, a proof template, a sabotage set and a
**brick claim** receipt keyed by `(name, version, parameters, netlist hash)`, with its own README
and quality gates. The chip **cites** the claim; it does not re-prove the brick. ING00 section 9.3
(a) says bricks live in the kit and a chip depends on the kit, never the reverse. Today Ingot-4's
blocks live in the chip crate `ingot4-netlist` and their proofs in `ingot4-proofs`; ING01 section 8
step 2 plans extracting them. Ingot-4004 is the first chip that *needs* the extraction.

### 5.2 `cbus4`: the inner interface (the parallel form of the 4-bit bus)

One interface for every memory and peripheral brick, a master (the core) and slaves. It is the
parallel image of what the MCS-4 bus carries serially, so a Level 2 adapter only serialises it.

| Signal | Dir (from core) | Width | Meaning |
|---|---|---:|---|
| `src_strobe` | out | 1 | one-clock pulse: latch `src` (executing `SRC`) |
| `src` | out | 8 | the register pair: `[7:6]` chip, `[5:4]` register, `[3:0]` character; **also** the ROM chip number in `[7:4]` |
| `cm_rom` | out | 1 | this instruction is a ROM-port instruction (`WRR`, `RDR`) |
| `cm_ram` | out | 4 | one-hot command lines from `DCL`, asserted for RAM instructions |
| `opa` | out | 4 | low nibble of the I/O instruction (selects `WRM`, `WR0..3`, ..., as on the real bus's `OPA`) |
| `wdata` | out | 4 | `ACC` |
| `rdata` | in | 4 | read data, **combinational in the same clock** (like the ROM contract) |
| `exec` | out | 1 | the instruction executes this clock (qualifies `cm_*`) |

Roughly 25 wires. Slaves must be pure functions of their stored state and these inputs; that is what
lets the core proof treat them as cut ports. Contracts (proposed assumption ids, matching ING01
section 9 item 5): `gate.memory.external-rom-combinational` (exists), `gate.memory.external-ram-contract`
(proposed), `gate.port.latch-contract` (new).

**Bank decode.** Which bank answers is `cm_ram`, derived from the core's 3-bit `DCL` latch. The
oracle-compatible profile maps `dcl[2:0]` to one-hot `cm_ram` as `bank = dcl & 3` (F5); Level 2 swaps
the decode. The chip-select rule is a *slave parameter* (`chip_select = Any | Id(n)`): the Level 1
oracle-identical composition instantiates four `ram4002` bricks, one per bank, with `chip_select =
Any` (ignoring `src[7:6]`, F2); a faithful 16-chip system instantiates 16 with `Id(0..3)` per bank.

### 5.3 The MCS-4 support chips as bricks

| Brick | Behaviour | Parameters | State (flops) | Existing today? |
|---|---|---|---:|---|
| **`port-latch`** | a 4-bit output latch with reset and write strobe, plus a 4-bit input read path | `width` (4), `has_input`, reset value | 4 | **new** (a `register` with a contract; `datapath::register` exists) |
| **`rom-cut`** | program memory as a **cut port**: the contract "`data` is a pure function of `addr`, valid in the same clock; unprogrammed reads `0x00`", with a `rom-model` (a byte slice) | `addr_bits` (8..12), `data_bits` (8) | 0 (outside our gates) | **new** as a named brick; the behaviour exists as the `TopCpu` slice |
| **`rom-table`** | a small ROM *built from our gates* from an image (a case table), same port as `rom-cut`, for tiny on-die programs | `addr_bits`, image | 0 flops, logic only | **new** |
| **`rom4001`** | `rom-cut` or `rom-table` for 256 bytes + a `port-latch` pair (output latch, input pins) + address-page select (`A3`) and ROM-chip select from `src[7:4]` | `chip_id`, `rom` source | 4 (+4 for a port with state) | **new** (composition of the above) |
| **`ram-array` + `sram-port`** | the storage: a gate-built flop array **or** an on-chip memory cut (macro outside our gates) with a stated read/write contract and a `ram-model` | `words`, `bits`, `kind = Flops \| Cut` | 0 (cut) or `words*bits` | `sram-port` and `ram-model` are named in ING01 4.2 but **new**; `datapath::regfile` is the nearest builder |
| **`ram4002`** | 4 registers x (16 main + 4 status) nibbles, an address latch (`src`), a 4-bit output `port-latch`, `cm_ram` and chip select | `chip_select`, `storage = Flops \| Cut` | 324 (256 main + 64 status + 4 output) | **new** |
| **`shift4003`** | a 10-bit serial-in shift register with parallel and serial outputs, clock enable | `width` (10) | 10 | **new**, cheap (a `shift-register`, listed in ING01 4.2 for 2M, with 4003 pins as an adapter) |

Why the cheap one is worth doing: `shift4003` is exactly the `shift-register` brick ING01 needs for
UART/SPI; building it here with a 4003-style adapter costs one small PR and gives Ingot-8M and the
GPU (`vga-timing` shifts pixels) a validated brick. The 4004-family's real 4003 connects keyboard,
display and printer lines; none of that is needed to claim ISA compatibility, so `shift4003` is
**optional for Level 1** and **required only if the owner wants a real display demo** (section 11).

### 5.4 Block-to-brick map for the core

"Reuse" names later users: **8** Ingot-8, **8M** the Ingot-8M MCU, **51M** Ingot-51M, **G** the GPU
branch, **4M** Ingot-4M (section 11).

| Block of Ingot-4004 | Brick | Exists today? | Parameters | Home | Reused by |
|---|---|---|---|---|---|
| 4-bit ripple adder, full adder | `adder` | yes: `hnl-builder::datapath::arith` | width 4 | kit (already) | 8, 8M, 51M, G |
| incrementer / decrementer / `is_zero` / `equals_const` | `arith-helpers` | yes: `datapath::arith` | width 4 | kit | all |
| `ALU` (add, sub, inc, cmp, rotate, `TCS/TCC`) | `alu-slice` | chip-local in `ingot4-netlist/src/alu.rs`; ING01 plans extraction | width 4; op table | **extract to kit**, chip supplies the op set | 8 (8 bits = 2 slices), G |
| `DAA` decimal adjust | `bcd-adjust` | **new** (ING01 lists it for rung 3) | width 4 | kit | 8 (8008 has none; 8080 `DAA`), 8M |
| `KBP` keyboard process | `onehot-encode` | **new**, small | n=4, error code | kit or chip-local; owner Q | 4M (keypad scan) |
| register file R0..R15, two write ports | `regfile` | yes: `datapath::regfile` | 16 x 4, 2 write ports | kit; chip wrapper `regs.rs` | 8, 8M, G |
| accumulator + carry | `acc-cy` | chip-local `acc.rs` | width 4 | chip; too specific | none |
| program counter + incrementer | `pc-counter` | chip-local `pc.rs`; `up_counter` exists | W = 8..12 | kit (`up_counter` plus load mux) | 8 (14-bit), 8M |
| return stack | `stack` | yes: `datapath::stack`; Ingot-4 uses it | depth 3, width W | kit | 8 (depth 7), 8M |
| fetch phase, IR, `HALTED` | `seq-fsm` | chip-local in `top.rs`; ING01 proposes a generic `seq-fsm` | 3 phases | chip now; kit later | 8, 8M |
| instruction decoder | `decode-pla` from `isa-table` | chip-local `decoder.rs`; `isa-table` is **new** | the 4004 table | chip; the table is data | 4M (same chip) |
| `JCN` condition (TEST polarity parameter) | chip-local | yes `jcn_taken` | polarity | chip | none |
| `FIN` address mux (PC or `{page,R0,R1}`) | `mux_tree` | yes | W | kit | all |
| `cbus4` master + protocol monitor | `cbus4` | **new** | opa, src width | kit (interface brick) | 4M, and its serial adapter |
| `DCL` 3-bit latch, decode to `cm_ram` | `register` + decode | yes | 3 | chip | 4M |

Honest accounting: of the 14 rows, 5 are existing kit builders (but with proofs still *chip-local*
inside `ingot4-proofs`, so their brick claims are new work), 3 are existing chip blocks to extract,
and 6 are new. The brick-claim receipt format itself does not exist yet (slice B0).

### 5.5 Where things live (the ING00 section 9.3 rule)

- **Kit crates** (no chip dependency): the brick families. Suggested names, subject to ING01 Q4
  (grow `datapath` or separate `hnl-bricks-*` crates): `hnl-bricks-arith` (`alu-slice`, `bcd-adjust`,
  `onehot-encode`), `hnl-bricks-mem` (`port-latch`, `rom-cut`, `rom-table`, `ram-array`, `sram-port`,
  `ram4002`, `rom4001`, `shift-register`), `hnl-bricks-bus` (`cbus4`, later the MCS-4 serial adapter).
  The reference models (`ram-model`, `port-model`, `rom-model`) go in the same crates, on `BvDomain`.
- **Chip crates**, siblings of the Ingot-4 ones: `ingot4004-isa` (the 46-instruction step model),
  `ingot4004-netlist` (core, top, wiring), `ingot4004-proofs` (program). They depend on the kit and
  on the *kit bricks extracted from* Ingot-4's blocks; they do **not** depend on `ingot4-netlist`
  (a chip-to-chip dependency is not covered by ING00 9.3, so extraction comes first). Ingot-4's
  proofs must stay green through the extraction, which is ING01 section 8's first evidence that
  bricks are a safe unit.

---

## 6. Microarchitecture deltas against `ingot4-netlist`

Reference: `src/top.rs` and `src/{alu,acc,regs,pc,stack,decoder}.rs`.

| Piece | Verdict | Detail |
|---|---|---|
| Register file (`regs.rs`) | **reused as is** | already two write ports for `FIM`; `INC`/`ISZ` add a write-data source (a mux input), no new port |
| PC (`pc.rs`), return stack (`stack.rs`) | **reused as is** | `JIN` and `ISZ` use existing load paths; at W=12 nothing changes |
| ALU (`alu.rs`) | **grows** | op codes `DAC`, `DAA`; `B` source gains `rdata` (RAM read) for `RDM/ADM/SBM/RDn/RDR`; the "13-15 reserved = HOLD" invariant is retired, so the ALU claim is re-issued |
| Accumulator/carry (`acc.rs`) | **grows** | `STC` carry source; `DAA` carry rule `CY OR cout` |
| Decoder (`decoder.rs`) | **grows** | from 21 to 47 defined terms (46 + `HLT`); gains `src`, `fin`, `jin`, `isz`, `inc`, and the I/O family keyed by `opa`; `0x2_` odd and `0x3_` stop being `NOP`; the 9-bit `(halted, byte)` case split of VER18 12.4 becomes about 47 cases |
| Fetch/phase (`top.rs`) | **grows** | phase gets a third value for `FIN`'s data clock; `rom_addr = fin_clock ? {PC[W-1:8],R0,R1} : PC`; PC enable off in that clock |
| `ISZ` | **new path** | a 4-bit incrementer (4 half adders) on the register read port, `is_zero`, `JCN`'s target logic |
| `cbus4` master | **new** | strobes decoded from the I/O family, `wdata = ACC`, `src` from the register read of the pair (two reads in the `SRC` clock: the register file is read through one mux today; `SRC` reads a pair = two registers, so either a second read port or a two-clock `SRC`). **Decision for the design slice:** add a second read mux (4 x 16:1 mux, about 60 `MUX2`) rather than a third clock-kind, because `src` must be one-clock for the bricks' latches; the same second port serves `FIN` (it needs `R0` and `R1` while the opcode's register is `Pp`) and `JIN` |
| `DCL` | **new** | 3 flops, written from `ACC[2:0]` |
| Debug peek (PF46 section 7.4) | **kept** | unchanged while halted; extended with a space select (section 9) |
| Reset | **kept** | asynchronous, every flop, PF46d section 7 |

The FIN question, answered directly: **the existing one-byte-per-clock model does not support it as
is**, because it assumes the ROM address is always the PC. It needs the third clock-kind above; the
rest of the model (ROM answers in the same clock, no wait states) survives.

---

## 7. Architectural state and the flop budget

The core owns only what the real CPU owns; storage is in bricks.

| State | Owner | W=12 | W=8 (window) |
|---|---|---:|---:|
| `R0..R15` | core | 64 | 64 |
| `ACC`, `CY` | core | 5 | 5 |
| `PC` | core | 12 | 8 |
| return stack, 3 slots + 2-bit pointer | core | 38 | 26 |
| `HALTED` | core | 1 | 1 |
| fetch phase (now 2 bits) + `IR` | core | 10 | 10 |
| `DCL` latch | core | 3 | 3 |
| **Core total** | | **133** | **117** |
| (Ingot-4 v1, for comparison: PF46 section 5) | | 129 | 113 |

Bricks (flops each), for a **Level 1, oracle-identical system**:

| Brick | Count | Flops each | Total |
|---|---:|---:|---:|
| `ram4002` (4 regs x 16 main, 4 x 4 status, 4 output, `src` latch 6) | 4 (one per bank, `chip_select = Any`) | 324 + 6 | 1,320 |
| ROM-port `port-latch` (the oracles' single `rom_port`) | 1 | 4 | 4 |
| **System total (W=12)** | | | **1,457** |

Cross-check against the oracle: 1,428 (07d2) = 64 + 5 + 12 + 38 (core) + 1,296 (RAM) + 8 (selectors)
+ 4 (ROM port) + 1 (halt). Ours differs by the fetch state (+10), the `DCL` width (+1), and the
`src` latches that now live in the RAM bricks (4 x 6 instead of one shared 6, +18). **The honest
number is what Yosys `stat` reports** (section 8).

Options for RAM that change these totals:

| Option | RAM flops | Notes |
|---|---:|---|
| **R4** four `ram4002` on die (oracle-identical) | 1,320 | the Level 1 reference system; multiple tiles on silicon |
| **R1** one `ram4002` on die, `banks = 1` profile | 330 | `DCL` ignored; corpus restricted to bank 0 by a profile guard (like W=8 rejecting programs over 256 bytes); first silicon candidate (Ingot-4M) |
| **R0 / external** RAM as an `sram-port` cut or off-die | 0 | needs pins (section 9) or Level 2 |

---

## 8. Area estimate (method; Yosys decides)

**Method.** Count flops and logic cells, price them with `sky130_fd_sc_hd` cell areas, compare with
the Tiny Tapeout tile. Figures below are from the author's general knowledge of that library and
must be replaced by `yosys synth; stat` output on the written netlists (PF46 section 12, PF-046e).
They are used only to size options.

- `dfxtp_1` about 20 um2, `dfrtp_1` (async reset) about 25 um2, `mux2_1` about 11 um2, `nand2_1`
  about 3.75 um2. A 1x1 Tiny Tapeout tile is on the order of 0.018 mm2 (about 18,000 um2) at
  roughly half to two thirds utilisation. **Re-verify tile size and pin counts against current Tiny
  Tapeout documentation before any commitment** (PF46 section 7.2).
- **Core.** PF46's 113 to 129 flops are about 1 to 2 tiles in its own estimate. Ingot-4004 adds 4
  flops, a second register-read mux (about 60 `MUX2`, 700 um2), `INC/ISZ` incrementer and zero
  detect (about 15 cells), `DAA` (about 25), `KBP` (about 12), a 12-bit address mux for `FIN`
  (12 `MUX2`, 130 um2), about 30 decode terms and the `cbus4` strobes (about 40 cells). Estimate
  **+250 to +400 cells, +15 to +25 % of the core**: still about **1 to 2 tiles**.
- **One `ram4002`.** 324 flops with write enable are `dfxtp` + a `mux2` each: about 31 um2, so about
  10,100 um2; read muxes (64:1 x 4 bits is 252 `MUX2`, 2,800 um2; status 16:1) and write decode
  add 3,000 to 4,000 um2. **About 13,000 to 14,000 um2, roughly 0.75 tile of cell area, 1 to 1.5
  tiles placed.** Four of them: **4 to 6 tiles**, which is why the oracle-identical RAM is a
  simulation/FPGA configuration and not the first silicon.
- **`rom-table`** of 64 bytes: a few hundred cells; 256 bytes, 1,000 or more (PF46 section 7.2
  estimated the same order).
- **`shift4003`**: 10 flops plus enables: negligible.

Reported results will be recorded in this section, replacing the estimates, by slice Z1.

---

## 9. Pin map options for Tiny Tapeout (8 in, 8 out, 8 bidirectional)

Pin count is the binding constraint, and it changes which level fits.

| Option | Level | Idea | What fits | What moves off chip |
|---|---|---|---|---|
| **P1** | 1, window | PF46 section 7.3 map unchanged: `ui_in` = ROM byte, `uo_out` = `PC[7:0]`, `uio[3:0]` = `ACC`/peek, `uio[4]` `CY`, `[5]` `HALTED`, `[6]` `PHASE`, `[7]` `TEST` in. RAM (R1) and the ports are **on die**; ports are observed through an extended peek | W=8: programs up to 256 bytes (a *profile*: `FIN`, `JIN`, `ISZ`, `JCN` stay in page; `JUN`/`JMS` truncated to 8 bits); no free pins | ROM only |
| **P2** | 1, full PC | `ui_in` = ROM byte, `uo_out` = `PC[7:0]`, `uio[3:0]` = `PC[11:8]` (out), `uio[4]` `TEST` in, `[5]` `HALTED`, `[6]` `PHASE`, `[7]` serial debug. While `HALTED`, `uo_out` is free and shows `R[ui_in[3:0]]`, `CY` and a space select. | the full 12-bit address; RAM R1 on die | ROM; `ACC`/`CY` as live pins (peek only) |
| **P3** | 2 | `uio[3:0]` = `D0-D3` (bidirectional, our `cbus4` serialised), `uo_out[0]` `SYNC`, `[1]` `CM-ROM`, `[5:2]` `CM-RAM0-3`, `ui_in[0]` `TEST`, `rst_n` `RESET`, `clk`; optionally two phase outputs on `uo_out[6]`, `[7]` | **fits easily**: 11 signal pins plus clock and reset; the 8-phase machine cycle is internal. 12-bit PC goes out as three nibbles `A1 A2 A3` | ROM, RAM and ports all off die: an RP2040/FPGA emulating 4001/4002/4003 at the slow clocks a demo board supports |

Two conclusions the owner should see. First, with the parallel Level 1 interface a chip that wants
*external* ROM **and** external RAM does not fit the pins (8 data + 12 address already use 20 of 24);
the pin-efficient route to a full external-memory system is **Level 2**, not Level 1. Second, a
**smaller silicon** for a full system is therefore Level 2 (core only on die, about 1 to 2 tiles),
while Level 1 on silicon is a *window* (P1/P2) with one RAM bank.

---

## 10. Verification plan (VER18 terms; never "proved")

Rungs follow ING00 section 3.1: `tested < bounded(N) < exhaustive < checked`, and hardware stops at
`checked`.

### 10.1 Brick level (each brick's own trust bundle)

| Brick | Reference model | Method | Rung | Sabotage set |
|---|---|---|---|---|
| `port-latch` | `port-model` | exhaustive (4 data, strobe, reset, read) | `exhaustive` (`domain: full`) | stuck bit, strobe ignored, reset ignored |
| `bcd-adjust` | `BvDomain` DAA | exhaustive (`ACC` 4 x `CY` 1) | `exhaustive`, plus SAT agreement (VER18 7.4 calibration) | wrong threshold (`>8`, `>10`), carry cleared |
| `onehot-encode` (`KBP`) | table | exhaustive over 16 inputs | `exhaustive` | one table entry wrong |
| `alu-slice` (extended) | `BvDomain` | exhaustive over ACC, B, `CY`, op | `exhaustive` + `checked` | existing mutation catalogue |
| `rom-table` | image | exhaustive over the address space (256 x 8) | `exhaustive` | one byte flipped |
| `rom-cut` | `rom-model` | a *contract*, no netlist; discharged by the port-cut proof in the chip | `checked` (contract) | n/a |
| `ram4002` | `ram-model` on `BvDomain` | step-equiv by SAT on the whole brick (324 state bits, comparable to the 64-bit regfile that already runs): write-then-read, status vs main isolation, address latch, bank/chip select; plus an **inductive invariant** (reset state is all zero; no aliasing between addresses) | `checked` at *exactly the instance proved* (ING01 4.3: a claim at one size is not a claim at another) | stuck address bit (aliasing), status/main swap, write enable on read, chip-select ignored |
| `shift4003` | `BvDomain` | step-equiv over 10 state bits | `exhaustive`-grade by SAT + enumeration | off-by-one shift, wrong end |
| `cbus4` | protocol monitor | the monitor is a checker usable in simulation and as a proof property; slave contract: output is a pure function of (state, inputs) | `checked` | a slave whose `rdata` depends on `wdata` in a read |

Each proof ships a mutant it must reject and a counterexample replayed on the concrete simulator
(VER18 7.2). Each gets a brick claim receipt keyed `(name, version, parameters, netlist hash)`.

### 10.2 Chip level: cite the bricks, prove the rest

- **Block proofs** for what is chip-local and new: the extended decoder (all 256 bytes,
  `exhaustive`), the `FIN` address mux, the `cbus4` master strobes.
- **Per-opcode-class miters** (VER18 11.2 case split, as the fallback if the monolithic refinement
  exceeds budget): partitions `K0 / K1 / FIN / SRC-DCL / RAM-read / RAM-write / port`.
- **Reset proof**: first and second form, as PF46d section 7 and VER18 12.4.2, over the new core
  flops and the `DCL` latch; each brick's reset is cited, not re-proved.
- **Invariants**: stack pointer != 3 (unchanged); `dcl` decode is one-hot or zero; `fin_clock`
  implies the PC enable is off; `phase` and `IR` consistent (a three-valued phase).
- **Whole-CPU refinement** (VER18 5.6): the netlist core with its slaves **cut** refines an extended
  `ingot4004-isa` step model. The step signature grows to
  `step(state, byte0, byte1, fin_byte, rdata, test) -> (state', io)` where `io` carries the `cbus4`
  outputs the step drives. This is a stuttering refinement with `K = 2` for two-byte instructions
  and for `FIN` (clock 2 observed on `rom_addr`, VER18 5.6 observation rule). Slaves enter only as
  their contracts.
- **Composition proof** (the first, section 11): core `o` bricks, as a transition system with the
  bricks' *models* in place of the cut ports, refines a Warrant machine "ISA step o memory/port
  machines". Its assumptions are exactly the cited brick claims plus the cut-port contracts.
  Rung `checked`, at the proved parameters.

### 10.3 Three-way lock-step on the full-ISA corpus

Programs we write ourselves; no third-party ROM images. They live in
`code/specs/data/ingot4004/corpus/` as assembler source plus generated hex and expected state, with
a `gen` and a `check` binary (ING00 4.4). Checklist (each item a named program):

| Class | Programs |
|---|---|
| Every instruction, every operand | one program per opcode family exercising all 16 register or immediate operands; `LDM`/`BBL` all 16 values; `INC` wrap at 15 with `CY` unchanged |
| `KBP` | all 16 inputs, results stored in registers |
| `DAA` | all 32 `(ACC, CY)` combinations, table-driven using `FIN` over a ROM table (so it also exercises `FIN`) |
| `DAC`, `IAC`, `TCS`, `TCC`, `STC`, `CMC`, `RAL`, `RAR` | all `ACC` x `CY` values |
| `ISZ` | wrap through 16 iterations; at `0x0FD`, `0x0FE` (page crossing of the 2-byte instruction and its target page) |
| `JCN` | every condition code with `ACC` and `CY` sweeps; at `0x0FE` and `0x0FF`; `C = 0x1`/`0x9` (TEST, pinned `oracle-vs-published`) |
| Page boundaries | `FIN` and `JIN` at `0x0FF`, `0x1FF`, `0xFFF` (**tagged `oracle-disagreement`, F1**); `FIN` at `0x0FE` (agree) |
| Stack | 3-deep and 4-deep `JMS` (overwrite), `BBL` on an empty stack (underflow read), all combined with `JUN` to `0xFFF` |
| RAM | write an address-derived pattern to all 256 main and 64 status nibbles in each of banks 0..3, read back, no aliasing; `SRC` with bits `[7:6]` set (`oracle-vs-published`, F2); `DCL` with `ACC` 0..15 (F5); `WMP` in all four banks; `WRR`/`RDR` loop-back (F4) |
| `ADM`, `SBM` | with carry in set and clear, over a sweep |
| Illegal bytes | `0x02..=0x0F`, `0xFE`, `0xFF`: netlist-only checks against the ISA model (the oracles error) |
| Existing | G1-G7, G5e, U1-U3 from PF46 section 10.3 stay and must still pass on the larger chip |

The lock-step trace tuple is extended (slice C2, finding F16) with `dcl`, the selected RAM address
(`src`), a digest of main and status RAM, the four output latches and the ROM port. For each program
the harness reports `agree`, `oracle-disagreement`, or `oracle-vs-published`.

### 10.4 Mutation controls

Existing: `cpu-lockstep/src/mutation.rs` and `ingot4-oracles/src/mutants.rs`. New: for every new
block, every single-gate edit of the cone of `Bad` (the VER18 12.4.2 sweep) is caught or shown
equivalent by the same engine; a bad-`KBP`-entry mutant must be caught by the `KBP` corpus program;
an aliased RAM mutant must be caught by the pattern program within its first read-back. **The
harness must fail within the first affected instruction** (PF46 section 15, PF-046f).

### 10.5 When the two oracles disagree

1. The harness stops at the first divergence, prints both traces and the last 5 instructions, and
   classifies it.
2. It is recorded as a numbered finding in section 3.2 (this spec's ledger) and as an `OBSERVED:`
   test (ING00 section 9.5) pinning both behaviours.
3. The owner decides which is right (using external documentation). The oracle crate is corrected in
   its own reviewed PR, and the corpus tag is removed.
4. Until then the netlist follows the reading chosen in section 3.2's recommendation, stated, and
   the affected programs stay out of the three-way claim.

---

## 11. Ingot-4M: the planned first microcontroller

**Ingot-4M** = Ingot-4004 + `rom4001` (built with `rom-table` or `rom-cut`) + one `ram4002` +
`port-latch` ports + optional `shift4003`, on one die, **polled I/O, no interrupts** (the 4004 has
none; ING01 5.1 makes the same choice for Ingot-8M). **Status: planned follow-on to Ingot-4004.**
The owner has decided the build order between Ingot-4M and Ingot-8 does not matter and that both
are built; this section therefore specifies 4M and does not argue the order. It is assembly of bricks
plus a top wrapper.

```
        +-------------------------- Ingot-4M ---------------------------+
 ui_in-->| input port-latch (RDR reads pins)                             |
uo_out<--| output port-latch (WRR/WMP drive pins)    Ingot-4004 core      |
  uio<-->| shift4003 (serial / display)     rom4001 (64-256 B on die)    |
         |                                  ram4002 x1 (R1)              |
         +---------------------------------------------------------------+
```

### 11.1 What Ingot-4M proves and demonstrates

- **Brick reuse.** `rom4001`, `ram4002`, `port-latch`, `shift-register`, `cbus4`, `alu-slice`,
  `regfile` and `stack` are each cited, by brick claim, by a second consumer; Ingot-8 and Ingot-8M
  later cite the same claims where parameters match (and re-prove where they do not, ING01 4.3).
- **The first composition proof** (section 10.2): core plus memory and port bricks on `cbus4`
  refines "ISA step composed with memory/port machines". Unlike Ingot-8M's peripherals (ING01 5.1
  records an oracle gap), the 4004 bricks have **independent historical oracles**: both Rust oracles
  model RAM, status, output latches and the port, so `ram4002` and `port-latch` are judged by
  separately written code.
- **Tiny Tapeout fit.** Tight: core 1 to 2 tiles, `ram4002` 1 to 1.5, a 64-byte ROM about 0.3, so
  **about 3 to 4 tiles** (estimate, section 8; Yosys decides). With ROM on die, `ui_in`, `uo_out` and
  `uio` can all be I/O pins.
- **Demos.** Blink (output latch toggled by an `ISZ` delay loop), read a button (`RDR`), a BCD counter
  on seven-segment digits (`DAA`, `WMP`), a keypad scan (`KBP`), a Busicom-style key-and-display loop
  with `shift4003`.
- **What it does not give.** No UART, timer or interrupts (those arrive with Ingot-8M and later);
  4-bit data; programs in assembly or Nib (Nib `static` lowering to RAM is a compiler task, section 12).
- **Cost.** One top wrapper, one demo ROM set, the composition proof's reuse (slice M1). The bricks
  are already required by Ingot-4004 Level 1.
- **Area and shuttle cost** are an owner matter; the 4M silicon profile is R1 (one RAM bank).

---

## 12. Software story

- **Assembler:** `intel-4004-assembler` already targets every Level 1 instruction except the 15
  mnemonics of F14; slice A1 adds them (and the `ISZ` page check, F15). Programs assembled today
  run unmodified.
- **Nib / IIR route** (ING02, ING03): the Nib compiler's 4004 backend (`ir-to-intel-4004-compiler`,
  and the `intel4004-backend` for jit/aot) uses only the Ingot-4 subset plus `SRC/RDM/WRM/DCL/WR_n/RD_n`
  for module globals. After Ingot-4004 those instructions have hardware. **Which statics could move to
  RAM** (PF46 Tier C note): Nib `static` variables currently fall back to registers (PF46 section 3.2);
  with RAM, statics beyond the 14 free registers, and arrays, could live in `ram4002`. That is a
  **compiler** change (ING02 slice), not a hardware one; this spec only guarantees the hardware
  exists and the corpus covers it.
- **Packager:** Intel HEX loads unchanged into any `rom-cut` model.
- **Backend profile:** the ING01 section 6.5 profile for `Ingot-4004` lists all 46 instructions; the
  `isa-table` for it is data, generated or checked against the decoder (ING01 4.4).

---

## 13. Slice plan: bricks first

One PR each. **Size:** S under a day, M a few days, L a week or more. **Model:** H = Haiku
(mechanical, from a template or a checklist in this spec), S = Sonnet (design-heavy). **GPU:**
whether it can run in parallel with the Ingot-G1 branch. The collision points with the GPU branch
are the shared kit crates (`hnl-builder`, brick-claim format, `ING00` section 2.1 which the other
agent edits) and workspace registration; kit changes should be serialised, chip crates are free.

### 13.1 Oracle ledger and tooling (independent; start immediately)

| Slice | Content | Acceptance | Size | Model | GPU parallel |
|---|---|---|---|---|---|
| **O1** | **Oracle fidelity ledger.** `OBSERVED:` tests pinning F1 to F8 (both oracles, side by side), including the FIN/JIN page-end disagreement, in a new test-only location (the oracles are not edited) | every finding of section 3.2 has a test that fails if either oracle's behaviour changes; the disagreement is a *passing test asserting they differ* | S | S | yes |
| **A1** | **Assembler completeness.** the 15 missing mnemonics, `ISZ` page check, encoders, round-trip test over all 256 bytes against both oracles' decode | `assemble(disassemble(x)) == x` for all defined opcodes; assembler ISZ cross-page rejected | S | H | yes |
| **O2** | Owner decisions X1 to X6 recorded (needs external documentation) | section 3.2 updated; corpus tags resolved | S | S (owner input) | yes |

### 13.2 Bricks (each its own PR with the full trust bundle)

| Slice | Content | Acceptance | Size | Model | GPU parallel |
|---|---|---|---|---|---|
| **B0** | **Brick contract and claim receipt.** format keyed `(name, version, parameters, netlist hash)`, `check` binary, README template, sabotage-set convention; retroactively issue claims for `ripple_adder`, `regfile`, `stack`, `register` from the existing proofs | a brick claim re-verifies from a clean checkout; Ingot-4 proofs stay green | M | S | **serialise with GPU**: it is the shared dependency |
| **B1** | `port-latch` brick + `port-model` | exhaustive, sabotage rejected, claim issued | S | H | after B0 |
| **B2** | `rom-cut` contract + `rom-model`, and `rom-table` builder; `rom4001` as their composition with ports | exhaustive on 256 x 8; `TopCpu` migrated to the brick with golden G1-G7 still passing | M | H (builder) + S review | after B0 |
| **B3** | `ram-array`, `sram-port`, `ram-model`, `ram4002` | SAT step-equiv at the instance, no-aliasing invariant, 4 sabotage mutants rejected, claim issued; `check` re-verifies | L | S | after B0 |
| **B4** | `shift-register` + `shift4003` adapter | step-equiv, sabotage; optional for Level 1 | S | H | after B0 |
| **B5** | `bcd-adjust` and `onehot-encode` bricks | exhaustive 32 and 16 cases; claims | S | H | after B0 |
| **B6** | **Extract Ingot-4 blocks to kit bricks**: `alu-slice` (extended op set), `regfile` wrapper, `pc-counter`, return `stack`; each gets a claim; `ingot4-netlist` consumes them | Ingot-4 `ingot4-proofs` receipts byte-identical or re-issued with explanation | L | S | serialise (touches `hnl-builder`) |
| **B7** | `cbus4` interface brick: signal spec, protocol monitor, master and slave model, contract text | monitor catches a sabotaged slave; Warrant contract drafted | M | S | after B0 |

### 13.3 Chip assembly

| Slice | Content | Acceptance | Size | Model | GPU parallel |
|---|---|---|---|---|---|
| **K1** | `ingot4004-isa`: the 46-instruction step model on `BvDomain` (INC, ISZ, JIN, STC, DAC, DAA, KBP, then FIN, SRC, DCL, I/O family via the `io` outputs) | model runs both concrete and symbolic; unit tests against both oracles over all defined bytes | L | S | yes |
| **K2** | `ingot4004-netlist` core: decoder, ALU ops, second register read, `ISZ`/`INC`, `FIN` clock, `DCL`, `cbus4` master | block tests; core runs the Ingot-4 corpus G1-G7 unchanged | L | S | yes (separate crate) |
| **K3** | System top, Level 1: core + 4 `ram4002` + `rom4001` + ports, W=12 and W=8 window; Tiny Tapeout wrappers for P1/P2 | netlist validates; `TopCpu`-style sim runs | M | S | yes |

### 13.4 Corpus and lock-step

| Slice | Content | Acceptance | Size | Model | GPU parallel |
|---|---|---|---|---|---|
| **C1** | Full-ISA corpus (section 10.3) as `.asm` + `gen`/`check` binaries; expectations from the behavioural oracle, cross-checked on the gate-level one, tagged per section 3.2 | every program assembles; `check` fails on drift; disagreements tagged, not hidden | L | H (writing, from the checklist) + S (tagging) | yes |
| **C2** | Extend `cpu-lockstep` trace tuple (RAM digest, status, ports, `dcl`, `src`) and adapters for the new system; keep old tuples valid | a deliberately aliased RAM is caught within its first read-back | M | S | no (touches `cpu-lockstep`, shared) |
| **C3** | Three-way run: oracle 1, oracle 2, netlist; reports `agree` / `oracle-disagreement` / `oracle-vs-published` | corpus agrees three ways except the tagged programs | M | S | no |

### 13.5 Proofs

| Slice | Content | Acceptance | Size | Model | GPU parallel |
|---|---|---|---|---|---|
| **P1** | Decoder and ALU extended block proofs (exhaustive + SAT, calibrated) | `domain: full` for the 256-byte decoder | M | H (template) | yes |
| **P2** | Reset proof (both forms) and invariants over the new core; per-class miters | UNSAT with accepted certificates, sabotage SAT | M | S | yes |
| **P3** | Whole-CPU refinement against `ingot4004-isa`, slaves as cut ports (`K = 2`), including `FIN` | `checked`, mutation sweep as VER18 12.4.2 | L | S | yes |
| **P4** | Composition proof: core + brick models refines the system machine; cites brick claims | `checked` at the instance, assumptions listed | L | S | no (needs B3, B7) |
| **P5** | Mutation controls for every new block and brick | each caught or shown equivalent | M | H | yes |

### 13.6 Hardware path, microcontroller, Level 2

| Slice | Content | Size | Model | GPU parallel |
|---|---|---|---|---|
| **Z1** | Verilog write-out, Verilator lint, Yosys `stat`: record real flops, cells and tile fit in section 8 | M | H | yes |
| **M1** | Ingot-4M top (section 11), demo ROM images (blink, button, BCD counter), composition proof reuse | M | S | yes |
| **L2** | **ING05, Level 2 spec** (an MCS-4-style bus adapter over `cbus4`, a new bus reference model, X4 DCL mapping, real chip select), then its builder and proofs | L | S | yes |

Suggested order: O1, A1 first (independent); B0, then B1/B2/B4/B5 in parallel (Haiku) with B3 and B7
(Sonnet); B6; K1 in parallel with B-slices; K2, K3; C1 then C2, C3; P1 to P5; Z1; then M1 and L2.

---

## 14. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| **Q1** | **Name and trademark.** Is "Ingot-4004" acceptable as a product name given PF46 section 2 bars "Intel 4004", "i4004" and "MCS-4"? Does a number alone avoid the problem, or does the part-number itself need clearance? | Keep "Ingot-4004" in internal docs; do a trademark and wording check before any public page, `info.yaml` or shuttle metadata; fallback name "Ingot-4D" |
| **Q2** | Which **level** first? | Level 1 as the floor, `cbus4` designed so Level 2 is additive (section 1); Level 3 not now |
| **Q3** | Ship the TT die with `HLT` (`0x01`) enabled? | Enabled in the oracle-compatible profile (lock-step needs it); a parameter, so a "pure" variant is free |
| **Q4** | RAM: on die, oracle-identical (R4), one bank (R1), or external via Level 2? | Level 1 reference system R4 (simulation, FPGA); first silicon R1; full external RAM only via Level 2 |
| **Q5** | W=12 PC pin cost on Tiny Tapeout: P2 uses 12 address pins and leaves four for control; P1 uses W=8. Which silicon profile? | Silicon P1 (W=8 window, in line with PF46), W=12 for FPGA and simulation; Level 2 is the real answer for 12 bits |
| **Q6** | Resolve the oracle findings X1 to X6 against the published documentation: `FIN`/`JIN` next-page rule (F1), 4002 chip select (F2), `RDR` pin vs loop-back (F4), `DCL` code mapping (F5), `TEST` polarity (F6), illegal bytes (F9). Who supplies the documentation? | Owner to supply or confirm; until then the netlist follows the behavioural oracle on F1 and active-low is a parameter on F6 |
| **Q7** | Do the oracle crates get **corrected** in their own PRs when a finding is confirmed, or do we freeze them and put a "compatible profile" layer in the harness? | Correct them (they define "compatible"), each in a reviewed PR with an `OBSERVED:` test |
| **Q8** | Chip crates: sibling `ingot4004-*` crates (recommended), or grow `ingot4-netlist` with a profile parameter? Where do the bricks live (ING01 Q4)? | Siblings, after B6 extraction; bricks in `hnl-bricks-*` crates |
| **Q9** | Is `KBP`'s `onehot-encode` a kit brick or chip-local? Is `shift4003` in scope for Level 1? | Kit brick (cheap, reused by key-matrix demos); `shift4003` optional until a display demo is wanted |
| **Q10** | `cbus4` chip-select: model the 4 chips per bank (16 `ram4002`) in the reference system, or keep the oracles' 4 x 1? | Keep 4 x 1 for Level 1 (matches the oracles); add `chip_select = Id(n)` as a brick parameter so Level 2 can use 16 |

---

## 15. Non-goals

- No electrical, pinout or cycle-level equivalence with vintage parts (Level 3 excluded).
- No interrupts, no program RAM (`WPM` is a no-op), no self-modifying code.
- No claim above `checked` for hardware; brick claims hold at the parameters proved, not above.
- No third-party ROM images in the corpus.
- No edits to `intel4004-simulator` or `intel4004-gatelevel` as part of the netlist work; corrections
  to them are separate, owner-approved PRs (Q7).
- No product page, `info.yaml` or tape-out metadata until Q1 is answered.
