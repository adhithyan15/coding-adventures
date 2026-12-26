# ING04 - Ingot-4X: a fully 4004-compatible CPU, built from reusable validated bricks

**Status:** Draft, revised after review (2026-12-15). Spec only: no implementation code, no new crates.
Owner answered the section 14 questions on 2026-12-15 with "Accept all defaults" (recorded per question there).
Updated 2026-12-26 with the K0 decisions (`ISA-ingot4x-step-model.md` sections 13 and 13.1): F1 is
fixed (#21593) and its status updated in 3.2 to 3.4, 10.3, 10.5 and 13.1; `TEST` wording fixed in
10.3.1; the `SRC` and `exec` rules added to 5.2; pointers to the step-model spec added.
**Parent:** ING00 (the family and the chip contract), ING01 (section 4 bricks, section 5
microcontrollers), PF46 (Ingot-4, the 21-opcode subset this chip grows from), PF46d
(its top level), VER18 (hardware proofs), 07d and 07d2 (the two 4004 oracles).
**Siblings (being written in parallel; ids may still move):** **ING05** (the brick kit: brick
format, kit crates, every brick slice, the `brick-models` crate) and **ING06** (the Level 2 bus
spec and its `nibble-bus-adapter`). This spec **owns**: the instruction set, the oracle ledger,
the `cbus4` signal semantics, and the chip (core, decoder, ALU, `acc-cy`, top level). It does **not**
own brick builders, brick claims or brick reference models; it cites them.
**Name:** **Ingot-4X** ("4" for the 4-bit Ingot family, "X" for the extended, full
instruction set). Settled by the owner on 2026-12-15, replacing the earlier working names
"Ingot-4C" and "Ingot-4004". The name deliberately carries no "4004": PF46 section 2 and ING00
section 1 bar "Intel 4004", "i4004" and "MCS-4" as product names, and this spec uses those terms
only to describe the *instruction set* and the *historical bus*.
**Tracking:** GitHub issues, not this file.
**Verified against:** the repository at `origin/main` 8c0683c5d06 (2026-12-15), by reading the
Rust sources and by running both oracles on probe programs (section 3), and amended after an
independent reviewer re-ran both oracles (26 probes, and a differential fuzz of 400 random ROMs
and 118,968 lock-stepped instructions), which confirmed all 46 encodings, the page rules and
findings F1, F4, F5, F6 and F8.

---

## 0. The one-paragraph version

Ingot-4 (PF46) runs 21 opcodes: 20 real 4004 instructions of the 46, plus the repository's `HLT`
convention. Ingot-4X is the chip that runs **all 46**, with architectural effects identical to
the two Rust 4004 oracles under a named profile (section 3.3), built as a **composition of
separately validated bricks**, not one big netlist. The CPU core keeps its registers, ALU, program
counter and return stack; everything the 4004 family keeps *outside* the CPU (program ROM, data
RAM, the I/O ports, the shift register) is a brick behind one small inner interface, `cbus4`. The
historical 4-bit multiplexed bus is then only an *adapter* over that interface (ING06). The same
ROM, RAM and port bricks later serve the first microcontroller (Ingot-4M, section 11), Ingot-8,
Ingot-8M and the GPU branch.

```
                      Ingot-4X core  (the only new "chip" logic)
   program ROM  <--cut--  fetch / decode / PC / stack / R0..R15 / ACC / CY / ALU+DAA+KBP
   (rom-cut)                                   |
                                               |  cbus4   (inner interface, section 5.2)
            +----------------+-----------------+---------------+------------------+
            |                |                 |               |                  |
     rom-port-chip     ram-reg-chip x N     port-latch    shift-register     (anything else
     ROM + 4-bit        4 regs x (16+4)     4-bit out/in      (w = 10)        that speaks cbus4)
     I/O port           + 4-bit out port
            \_______ Level 2 (ING06): nibble-bus-adapter sits between the core's cbus4 and real
                     or emulated 4001/4002/4003-style parts _______/
```

---

## 1. What "4004-compatible" means here

The repository contains two independent implementations of the 4004 instruction set,
`intel4004-simulator` (behavioural, 07d) and `intel4004-gatelevel` (07d2). They are *our*
definition of the 4004. The floor is: **every instruction behaves as the oracles say**, under a
named profile (section 3.3). Where the oracles disagree with each other, or with published
silicon behaviour, that is an *oracle finding* (section 3) resolved by an owner decision.

| Level | Name | What it promises | Who judges it |
|---|---|---|---|
| **1** | ISA-compatible | All 46 instructions, oracle-identical architectural state after every instruction. Programs assembled with `intel-4004-assembler` run unmodified. Our own simple interface: byte-wide ROM answered in the same clock (as Ingot-4); RAM and ports as bricks behind `cbus4` | both Rust oracles, lock-step (section 10) |
| **2** | Bus/pin-compatible | `cbus4` serialised onto an MCS-4-style bus: `D0-D3`, `SYNC`, `CM-ROM`, `CM-RAM0-3`, `TEST`, `RESET`, the 8-clock machine cycle. Protocol-compatible with 4001/4002/4003-style parts or emulations of them. Specified in ING06 | a *new* reference model of the bus (no oracle exists today), plus the Level 1 oracles through the adapter |
| **3** | Cycle-accurate | Instruction timing in clock periods equals the real part | nothing in the repo; needs a cycle table from external documentation |

**Recommendation: build Level 1 first, as the floor, with a `core_en` clock enable in the core from
the start (section 6), so Level 2 is purely additive and does not change the core's netlist hash.**

1. Level 1 has two oracles that can judge it. Level 2 has none in the repo.
2. Level 2 needs Level 1's core unchanged: the bus adapter wraps the core.
3. `cbus4` is deliberately the *parallel form of the MCS-4 bus*, so Level 2 is a serialiser plus a
   protocol monitor, not a redesign.
4. Level 3 is not recommended yet: no oracle, no cycle table, no software depends on timing.

Two honesty notes. Level 2 does **not** mean our chip plugs into a vintage board: the original
parts are PMOS devices with voltage levels our CMOS pads cannot drive or tolerate. "Compatible"
there means *protocol*-compatible with parts we build or emulate (an RP2040 or FPGA on the Tiny
Tapeout demo board). And no claim stronger than `checked` is made for any hardware (ING00 3.1).

---

## 2. What exists today (inventory, by path)

| Item | Path | What it is, as verified from source |
|---|---|---|
| Behavioural oracle | `code/packages/rust/intel4004-simulator/src/lib.rs` | All 46 instructions plus `HLT`; RAM 4x4x16 main, 4x4x4 status, 4 output latches, one ROM-port latch |
| Gate-level oracle | `code/packages/rust/intel4004-gatelevel/src/{cpu,decoder,ram,pc,stack,registers,gate_alu}.rs` | Same instruction set through gate functions; 1,428 flops (`FLIP_FLOP_COUNT`) |
| Assembler | `code/packages/rust/intel-4004-assembler/src/lib.rs` | Two-pass; **15 of the 16 `0xE_` I/O and RAM mnemonics are missing** (F14) |
| Packager | `code/packages/rust/intel-4004-packager/src/lib.rs` | Intel HEX encode/decode |
| Encoder / backend | `code/packages/rust/intel4004-encoder`, `intel4004-backend` | Encodes `LDM LD ADD XCH CLC FIM SRC WRM RDM WR_n RD_n DCL JUN`; the backend lowers module globals to `LDM bank; DCL; FIM; SRC; WRM/RDM or WR0..3/RD0..3` with `bank = slot / 64` (`emit_ram_select`, lines 314 and 331-332) |
| Ingot-4 blocks and top | `code/packages/rust/ingot4-netlist/src/{alu,acc,regs,pc,stack,decoder,top,topsim}.rs` | Six blocks plus top (PF46d); `build_top(width)` for W=8, 12 |
| Ingot-4 ISA step model | `code/packages/rust/ingot4-isa/src/{step,state,concrete,symbolic,defect,oracle}.rs`, spec `ISA-ingot4-step-model.md` | `step(state, byte0, byte1, test)` over `BvDomain`; 21 opcodes |
| Netlist kit | `code/packages/rust/hnl-builder` (`builder.rs`, `datapath/{arith,select,seq}.rs`) | `ripple_adder`, `incrementer`, `decrementer`, `subtractor`, `is_zero`, `equals_const`, `mux_tree`, `decoder`, `register`, `regfile`, `up_counter`, `stack` in inline/module/instance forms |
| Simulator | `code/packages/rust/hardware-vm/src/hnl.rs` | Cycle-accurate HNL simulator |
| AIG / proofs | `code/packages/rust/hnl-aig`, `hw-proof` | `comb-equiv`, `step-equiv`, `reset`, `invariant`, `refine` claims with DRAT-checked certificates and mutation controls |
| Lock-step | `code/packages/rust/cpu-lockstep` (`state.rs`, `adapters.rs`, `runner.rs`, `mutation.rs`) | Trace tuple has **no RAM, port, bank or SRC state** (F16); `normalise_mnemonic` keeps only the first word's letters and digits |
| Oracles for the netlist | `code/packages/rust/ingot4-oracles` | Netlist oracle, stimulus, mutants |
| Verilog | `code/packages/rust/hnl-verilog` | HNL to structural Verilog |
| Programs | `code/programs/rust/ingot4-proofs`, `code/programs/rust/ingot4-golden` | Proofs program with receipts; golden corpus generator/checker; fixtures under `code/specs/data/ingot4/golden/` |

**Not found anywhere in the tree**: the brick-claim receipt format, `isa-table`, `sram-port`,
`ram-model`, `port-model`, `rom-cut` as a named brick. ING01 proposes them in text and ING05 is
specifying them. ROM today is a slice handed to `TopCpu` (`topsim.rs`), not a brick.

---

## 3. The oracle-fidelity audit

A CPU that matches the oracles will match their mistakes, so before designing anything we read both
oracles instruction by instruction and **ran both on probe programs** (scratch crates, not
committed, depending on both oracles by path); a reviewer then re-ran them independently.

**Provenance of "published behaviour".** The repo contains no copy of the MCS-4 data sheet or user
manual. Statements below about published silicon come from the review, which used **search
summaries, not primary documents**. They are labelled with an X number, and every X item keeps
"confirm against the primary PDF" as an owner action even when marked settled.

### 3.1 Agreements (verified by reading both sources; these define "compatible")

| Area | What both oracles do |
|---|---|
| `ADD`, `SUB`, `ADM`, `SBM` | `ADD`: `{CY,ACC} <- ACC + Rn + CY`. `SUB`/`SBM`: `ACC + ~x + ~CY`, `CY = carry out` (1 means no borrow) |
| `INC`, `ISZ` | `INC` leaves `CY` untouched; `ISZ` increments, branches if the result is non-zero, target `((address+2) & 0xF00) | operand` |
| `IAC`, `DAC` | `IAC`: `CY` = carry out. `DAC`: `ACC-1`, `CY = 1` iff `ACC != 0` (no borrow) |
| `TCS` | `ACC <- CY ? 10 : 9; CY <- 0` |
| `STC`, `CMC`, `CLC`, `CLB`, `CMA`, `TCC` | as PF46 section 4.2 |
| `DAA` | if `ACC > 9` or `CY`: `ACC <- (ACC + 6) & 0xF`, `CY` set if that overflowed, otherwise `CY` **unchanged** |
| `KBP` | `0->0, 1->1, 2->2, 4->3, 8->4, anything else -> 15` |
| `RAL`, `RAR` | rotate through carry |
| `JCN` | 4-bit condition, tests OR-ed, bit 3 inverts the OR; `C=0x8` always jumps; target page is that of the address *after* the instruction. (The oracles print different mnemonic strings, `JCN 0x4,0x0E` versus `JCN 4,0E`; slice C3 must confirm the runner's normaliser folds them.) |
| `JMS`/`BBL` | push `address+2` (12 bits), circular 3-slot stack, no overflow or underflow detection (but see F17) |
| Illegal bytes | `0x02..=0x0F`, `0xFE`, `0xFF` are an error in both (`UnknownOpcode`) |
| `WPM` | a one-byte no-op in both |
| Reset | everything zero, including RAM, status, output latches, port latch |

### 3.2 Findings (disagreements and gaps)

Marked **V** (verified by running both oracles), **S** (verified by reading source), **X** (needs
external documentation; see 3.4).

| # | Finding | Evidence | Status |
|---|---|---|---|
| **F1** | **`FIN` and `JIN` on the last byte of a page: the oracles disagreed (fixed, #21593).** Before the fix, `FIN` at `0x0FF` with `P0=0x10`: behavioural read `ROM[0x110]`, gate-level read `ROM[0x010]`. `JIN` at `0x0FF` with `P1=0x20`: behavioural jumped to `0x120`, gate-level to `0x020`. Cause: the behavioural `step()` increments `pc` before `execute`, so its `pc & 0xF00` is the page of the *next* byte; the gate-level read `pc` before incrementing. 07d2 claimed a differential over all 256 first bytes, which evidently never put one at a page end. **A netlist gets the next-page reading naturally:** `JIN` executes in its fetch clock, so its page comes from the incrementer output (`pc.next`), exactly as `top.rs` does for `JCN` (the `jcn_tgt` page comes from `pco.next`); `FIN` runs in the clock after the PC advanced | V | **Fixed (#21593).** X1 settled: the next page. The behavioural oracle was right; `intel4004-gatelevel` is corrected, so both oracles agree and page-end corpus programs need no F1 tag |
| **F2** | **`SRC` drops the chip-select bits.** Both take only `[5:4]` (register) and `[3:0]` (character); `[7:6]` is discarded. The oracles model 4 banks of **one** 4002-equivalent each (1,296 flops = 4 x 324) | S | **X2**, likely settled (a real bank has up to 4 chips selected by `[7:6]`); awaits primary-PDF confirmation. Kept by the `single-chip-per-bank` profile (3.3) |
| **F3** | **`WMP` writes a per-bank output latch** (`ram_output[bank]`), not per chip. Follows F2 | S | follows F2 |
| **F4** | **`WRR`/`RDR` use one 4-bit latch**; the ROM chip number (`src[7:4]`) is ignored and **`RDR` returns what `WRR` last wrote** (loop-back; verified `LDM 7; WRR; CLB; RDR` leaves `ACC=7` in both). Real `RDR` reads the port's *input pins* | V | **X3**, likely settled; awaits PDF. Level 1 treats the port as an *environment* (5.2): the lock-step adapter models the loop-back (slice C4), a deployed chip attaches pins |
| **F5** | **`DCL` is wrong for code 3 and for codes 4 to 7.** The oracles compute `bank = ACC & 7`, then `& 3` if above 3. Published `DCL`: `ACC[2:0]` = `000`, `001`, `010`, `100` assert exactly `CM-RAM0`, `1`, `2`, `3`; the other codes (`011`, `101`, `110`, `111`) assert **several** lines at once. So `ACC=3` selects `CM-RAM1` **and** `CM-RAM2`, not bank 3, and `ACC=4` selects `CM-RAM3`, not bank 0. Verified: `LDM 4; DCL` leaves bank 0 in both oracles. **Consequence for software:** `intel4004-backend` (`emit_ram_select`, lines 314 and 331-332) emits `LDM bank; DCL` with `bank = slot / 64`, i.e. **code 3 for the fourth bank**. That is correct only on the oracles' convention and would select two chips on the published part, and it **breaks if the oracles are corrected** | V + X | **X4 settled as stated.** Default (Q7): keep the oracles' `DCL` in the `single-chip-per-bank` profile; the published mapping is the Level 2 / `published` profile. If the owner ever corrects the oracle, slice O4 changes the backend's bank encoding to `0/1/2/4` **in the same PR**. The core stores `dcl[2:0]` and decodes to `cm_ram[3:0]` in one replaceable place |
| **F6** | **`JCN` TEST bit: both oracles tie the pin to "not asserted"**; `C=0x1` never jumps, `C=0x9` always jumps (verified). PF46 section 4.2 defines Ingot-4's `TEST` as active high; published silicon fires the condition when the sampled input is **0** | V + X | **X5**, likely settled; awaits PDF. Section 3.5 defines the parameter and the PF46 pin-map trap |
| **F7** | `WPM` is a no-op in both (it exists for program-RAM systems) | S | none for Level 1 |
| **F8** | **PC wrap.** Behavioural: no wrap; a fetch at `pc >= memory.len()` is `AddressOutOfRange`. Gate-level: 12-bit wrap (PF46 10.1) | S | corpus stays below 4 KiB; no program runs off the end |
| **F9** | `0x01 HLT` is a repository convention, not a 4004 opcode; `0x02..=0x0F`, `0xFE`, `0xFF` are rejected by both oracles | S | **X6 unresolved; default `NOP`** (owner accepted the default, 2026-12-15; 4.4). A recollection (unconfirmed) is that `0x01` was `HLT` on the later 4040, so the repo's `HLT` may be 4040-compatible |
| **F10** | `intel4004-encoder` documents `JUN 0x000` as a halt "every 4004 simulator recognises". Neither does: `run` stops only when the `halted` flag (`0x01`) is set. A program ending in `HALT_LOOP` runs to the step limit | S | documentation bug; slice O5 |
| **F11** | RAM is 4 x (4 regs x (16 main + 4 status)) nibbles with 4 output latches (07d/07d2) | S | consistent with F2 |
| **F12** | Unprogrammed bytes read `0x00` = `NOP` in both loaders | S | matches PF46d section 2 |
| **F13** | Stack pointer conventions differ in the oracles' internals but not in behaviour; the normaliser handles it | S | none |
| **F14** | **Assembler gaps.** `intel-4004-assembler` encodes `WRM` but none of `WMP WRR WPM WR0 WR1 WR2 WR3 SBM RDM RDR ADM RD0 RD1 RD2 RD3` (15 mnemonics) | V | slice A1 |
| **F15** | **`ISZ` is not page-checked** by the assembler (`JCN` is); an `ISZ` to another page silently jumps wrongly | S | slice A1 |
| **F16** | **The lock-step trace tuple has no RAM, status, port, bank or SRC state** (`cpu-lockstep/src/state.rs`); a RAM bug would be invisible | S | slice C2 |
| **F17** | **Stack overflow ring.** Both oracles model a 3-slot ring **plus a separate PC**; the published part has **four address registers with the PC as one of them**. Probe (verified in both oracles): four nested `JMS` then four `BBL` returns to the **fourth return address a second time** (the first return address was overwritten) | V | **X7**, published behaviour unconfirmed. Level 1 follows the oracles. The 4-deep `JMS` and empty-`BBL` corpus programs are tagged `oracle-vs-published` |
| **F18** | **`SRC` latching.** The oracles latch the `SRC` address (`ram_register`, `ram_character`) in the CPU, so it applies to the next RAM/port instruction **whatever `DCL` selects**, and a later `DCL` does not re-address it. A real 4002 latches `SRC` **only if it is the selected chip at that moment** (its command line asserted during `SRC`). So `SRC; DCL; WRM` differs: the oracles write the address given to `SRC`; a real chip that was not selected during `SRC` would not have latched it | S + X | **X8**. New parameter `src_latch = Broadcast \| Selected` (5.2): the oracles are `Broadcast` (the `single-chip-per-bank` profile), a real 4002 is `Selected`. Corpus program `ram-src-dcl-order` (10.3) |

**Where the oracles cannot vote.** F2 to F6 and F17, F18 (both agree and
silicon may differ). F1, where the two oracles disagreed, is fixed (#21593). The corpus tags each affected program `oracle-disagreement` or
`oracle-vs-published`, and the harness reports `agree`, `oracle-disagreement` or
`oracle-vs-published` instead of a bare pass. No tagged program counts toward the three-way claim
until the owner decides; a decided correction lands in the oracle crate in its own reviewed PR.

### 3.3 The named profiles

| Profile | Definition | Used by |
|---|---|---|
| **`single-chip-per-bank`** (the oracle profile; **Level 1 default**) | `SRC` drops `[7:6]` (`chip_select = Any`), `src_latch = Broadcast`, `DCL`: `bank = ACC[1:0]` after `& 7` as the oracles do, one 4-bit ROM-port latch with loop-back `RDR`, 3-slot ring + separate PC stack, `TEST` never asserted, `HLT` on. F1 is taken as the next page, as both oracles now do (#21593) | lock-step, the corpus, Ingot-4M, FPGA |
| **`published`** (the Level 2 target) | chip select honoured, `src_latch = Selected`, published `DCL` code mapping (`cm_ram` can be multi-hot), `RDR` reads pins, 4-register address stack, `TEST` polarity per the part | ING06; needs a new reference model |

Q7 default (owner accepted, 2026-12-15): keep the oracle behaviour for `DCL`, `SRC` chip select, port loop-back and stack ring as
the named `single-chip-per-bank` profile, **correct only F1** (done, #21593).

### 3.4 External checks (X items)

| X | Subject | Status (sources were search summaries) |
|---|---|---|
| X1 | `FIN`/`JIN` page at the last byte | **Settled:** next page; the gate-level oracle was wrong and is fixed (#21593) |
| X2 | `SRC` `[7:6]` chip select (F2) | Likely settled; confirm in the primary PDF |
| X3 | `RDR` reads pins, not the `WRR` latch (F4) | Likely settled; confirm |
| X4 | `DCL` code mapping (F5) | **Settled** (above) |
| X5 | `TEST` true when the sampled input is 0 (F6) | Likely settled; confirm |
| X6 | behaviour of `0x01` and the other undefined bytes (F9) | **Unresolved; default `NOP`** (owner accepted the default, 2026-12-15); 4040 `HLT` recollection unconfirmed |
| X7 | stack overflow semantics (F17) | Unconfirmed |
| X8 | `SRC` latched only by the selected chip (F18) | Unconfirmed |

### 3.5 The `TEST` parameter, defined logically

**The `JCN` bit-0 condition is true when the sampled `TEST` input is `0`** (published polarity,
X5). With a `test_polarity` parameter the core could instead fire on 1, but the compatible profile
uses the published reading. Two consequences:

1. **A PF46 trap.** PF46 section 7.3 says `uio[7]` is `TEST` and "tie low if unused". With the
   published polarity, a pin tied low makes **every `JCN` bit-0 condition fire**. On the compatible
   profile an unused `TEST` pin must be **tied high**; the lock-step adapters tie it to the value
   that means "not asserted" (1), which reproduces both oracles' behaviour (`C=0x1` never jumps).
2. **Synchronisers.** `TEST` and the `RDR` input pins are asynchronous to the core clock; the wrapper
   adds a **2-flop synchroniser** on each (2 flops for `TEST`, 8 for a 4-bit `RDR` port: pins to a
   `sync2` stage before `cbus4`/the core). They are pin-side wrapper logic, outside the lock-step
   comparison, which drives the synchronised value directly.

---

## 4. The gap table: Ingot-4 v1 versus the full instruction set

Ingot-4 v1 implements 21 opcodes: 20 of the 46 real instructions (`NOP JCN FIM JUN JMS ADD SUB LD
XCH BBL LDM CLB CLC IAC CMC CMA RAL RAR TCC TCS`) plus `HLT`. **26 real instructions are missing.**
`W` is the program-counter width; the architectural width is 12.

### 4.1 Tier K1: pure core, no memory (7 instructions)

| Instr | Encoding | Bytes | Semantics (oracle) | Datapath / decoder / state it needs |
|---|---|---:|---|---|
| `INC Rn` | `0110 RRRR` | 1 | `Rn <- Rn+1 mod 16`; `CY` unchanged | a 4-bit incrementer on the register read port, a third source on the register write-data mux; one decode term. The ALU cannot do it (its A input is `ACC`) |
| `ISZ Rn,A` | `0111 RRRR`, `AAAA AAAA` | 2 | `Rn <- Rn+1`; if result != 0, `PC <- {page of next instr, A}` | the same incrementer, a 4-input zero detect, the `JCN` target path, a write in the second clock |
| `JIN Pp` | `0011 PPP1` | 1 | `PC <- {page, Rp:Rp+1}` | PC load from the register pair; page from the incrementer output (F1, X1) |
| `STC` | `1111 1010` | 1 | `CY <- 1` | a constant into the carry write mux |
| `DAC` | `1111 1000` | 1 | see 3.1 | an ALU op: `ACC + 1111`, `CY = carry out` |
| `DAA` | `1111 1011` | 1 | see 3.1 | an ALU op: B = `0110` when `ACC>9 or CY`, else `0000`; `CY <- CY OR carry-out`; the `bcd-adjust` brick (w=4) |
| `KBP` | `1111 1100` | 1 | see 3.1 | the `onehot-encode` brick (n=4, err=15): about 12 gates, a new result-mux source |

PF46 section 6.4 defines ALU op codes 13 to 15 as "reserved, behave as `HOLD`", and the decoder and
ALU proofs rely on that. K1 needs four new result behaviours (`DAC`, `DAA`, `KBP`, `STC`). Either
the op field widens to 5 bits or `STC` becomes a carry-write control. **Either way the Ingot-4
decoder proof (all 256 bytes) and ALU proof (`domain: full`) are redone**, because the ALU,
decoders and `acc-cy` are **chip-local** (not kit bricks): that is why Ingot-4X gets sibling chip
crates rather than an in-place edit (5.5).

### 4.2 Tier K2: a second ROM read (1 instruction)

| Instr | Encoding | Bytes | Semantics | Needs |
|---|---|---:|---|---|
| `FIN Pp` | `0011 PPP0` | 1 | `Pp <- ROM[{page, R0:R1}]` | the **one-byte-per-clock model does not cover it as is**: PF46d section 4.1 has two phases and `rom_addr = PC` always. `FIN` needs a *third* clock kind: clock 1 reads the opcode (PC advances), clock 2 drives `rom_addr = {PC[W-1:8], R0, R1}` (PC held) and writes the byte to the pair through the two `FIM` write ports. Cost: `rom_addr` becomes a W-bit 2:1 mux (12 `MUX2`), `phase` becomes `{0, 1, 2}` (so **`phase != 3` is an invariant**), the `FIM` write path reused, PC enable gated in clock 2. The ROM port contract (same-clock answer) already allows it. `PC` has advanced when clock 2 uses its page, so the natural netlist behaviour is the next-page reading (F1) |

### 4.3 Tier K3: memory and ports (18 instructions)

All talk to bricks over `cbus4` (5.2); the core holds only the `DCL` latch.

| Instr | Encoding | Bytes | Semantics | Core needs |
|---|---|---:|---|---|
| `SRC Pp` | `0010 PPP1` | 1 | send the 8-bit pair as an address to RAM/ROM bricks | `src_strobe` plus the pair byte on `cbus4`. Shares `FIM`'s `0x2_` row (odd = `SRC`; today `NOP`) |
| `DCL` | `1111 1101` | 1 | select the RAM command lines from `ACC` | a 3-bit latch; decode to `cm_ram[3:0]` in one place (F5) |
| `WRM` `E0` | | 1 | main char `<- ACC` | `cbus4` write strobe |
| `RDM` `E9` | | 1 | `ACC <- main char` | `rdata` into the ALU B-mux (`PASS_B`) |
| `WR0-WR3` `E4-E7` | | 1 | status char n `<- ACC` | as `WRM`, `opa` carries n |
| `RD0-RD3` `EC-EF` | | 1 | `ACC <- status char n` | as `RDM` |
| `ADM` `EB` | | 1 | `ACC <- ACC + main + CY` | ALU `ADD` with B = `rdata` |
| `SBM` `E8` | | 1 | `ACC <- ACC + ~main + ~CY` | ALU `SUB` with B = `rdata` |
| `WMP` `E1` | | 1 | RAM output port `<- ACC` | strobe, `cm_ram` selected |
| `WRR` `E2` | | 1 | ROM port `<- ACC` | `cm_rom` strobe |
| `RDR` `EA` | | 1 | `ACC <- ROM port` | `rdata` |
| `WPM` `E3` | | 1 | no-op (F7) | decode term only |

7 + 1 + 18 = 26; 20 + 26 = 46.

### 4.4 `HLT`, `0x01`, and the illegal bytes (compatible mode)

- **`HLT` stays, as a profile parameter `hlt_enable`**, **on** in the oracle-compatible profile
  (Q3). With it off, `0x01` decodes as `NOP`.
- **`0x02..=0x0F`, `0xFE`, `0xFF` stay one-byte `NOP`** (PF46 4.3 Tier D rule), checked against the
  ISA model, not by oracle vote. X6 is unresolved; default `NOP` (owner accepted the default, 2026-12-15).
- The 12-bit PC, the 3-slot ring and the page rules are as in 3.1, with F1 taken as next page.

---

## 5. The architecture: a small core and bricks behind `cbus4`

### 5.1 Why bricks, and who owns what

A brick (ING01 4.1, specified by **ING05**) is a builder, a reference model, a Warrant contract, a
proof template, a sabotage set and a **brick claim** receipt keyed `(name, version, parameters,
netlist hash)`. The chip **cites** the claim and does not re-check the brick. ING00 9.3 (a): bricks
live in the kit, a chip depends on the kit, never the reverse.

| Owned by ING04 | Owned by ING05 (this spec cites it) | Owned by ING06 |
|---|---|---|
| the 46-instruction ISA and step model (step semantics pinned down in `ISA-ingot4x-step-model.md`), the oracle ledger and profiles, the `cbus4` **signal semantics** (5.2), the chip: core, decoder, ALU, `acc-cy`, fetch FSM, top level | the brick format, claim receipts, kit crates, every brick builder, the `brick-models` crate (reference models), the `cbus4` **brick, its protocol monitor and its claim**, all brick slices | the Level 2 bus and its `nibble-bus-adapter` |

### 5.2 `cbus4`: the inner interface (signal semantics owned here)

One interface for every memory and peripheral brick: a master (the core) and slaves. It is the
parallel image of what the MCS-4 bus carries serially.

| Signal | Dir (from core) | Width | Meaning |
|---|---|---:|---|
| `src_strobe` | out | 1 | one-clock pulse: latch `src` (executing `SRC`) |
| `src` | out | 8 | the register pair: `[7:6]` chip, `[5:4]` register, `[3:0]` character; `[7:4]` is also the ROM chip number |
| `cm_rom` | out | 1 | a ROM-port instruction (`WRR`, `RDR`); not asserted during `SRC` (rule 6) |
| `cm_ram` | out | 4 | command lines from `DCL`, asserted for RAM instructions and during `SRC` (rule 6). One-hot or zero in the `single-chip-per-bank` profile; **multi-hot is legal** in the `published` profile |
| `opa` | out | 4 | low nibble of the I/O instruction; no slave decodes it during `SRC` (rule 6) |
| `wdata` | out | 4 | `ACC` |
| `rdata` | in | 4 | read data, combinational in the same clock |
| `exec` | out | 1 | the instruction executes this clock (qualifies `cm_*`; rule 7) |

Rules:

1. **`rdata` is the OR of the slaves**, each slave **driving 0 when unselected**. Several slaves
   selected at once (multi-hot `cm_ram`) therefore read as the OR, a defined value.
2. **Master-side rule: no `cbus4` output and no `rom_addr` may depend combinationally on `rdata`.**
   `rdata` reaches only the ALU B input and then `ACC`. This makes a slave's answer unable to feed
   back into its own question, and it is what the protocol monitor checks.
3. **`src_latch = Broadcast | Selected`** (a slave parameter). `Broadcast`: a slave latches `src` on
   every `src_strobe` whatever `cm_ram`/`cm_rom` say (the oracles, F18). `Selected`: it latches only
   if its command line is asserted during `SRC` (a real 4002).
4. **Chip select** is a slave parameter `chip_select = Any | Id(n)`. `Any` ignores `src[7:6]` (F2).
   `Id(n)` needs **a select flop per RAM chip** (and one for each ROM-port chip), recording that
   this chip was addressed by the last `SRC`.
5. Contracts (assumption ids): `cut.rom.function-of-address` (proposed; the `rom-cut` contract,
   `brick-proofs/contracts/rom-cut.md`), `gate.memory.external-rom-combinational` (exists),
   `gate.memory.external-ram-contract` (proposed, ING01 section 9), `gate.port.latch-contract` (new).
   These are **assumptions** about deployed slaves, not checked results.
6. **During `SRC`**, `cm_ram` is asserted (from `DCL`, so a `Selected` slave can latch) and `cm_rom`
   is **not**. `src_strobe` takes priority: **no slave decodes `opa` during `SRC`**. The ING05
   `ram-reg-chip` must follow the same rule. ROM-port chips are chosen by `src[7:4]`, which
   `src_strobe` carries, so ING06's adapter may drive its ROM pin as `cm_rom OR src_strobe` without
   changing the core's netlist hash. The historical part's behaviour on this point is **unverified**
   and is tracked with the X items (3.4).
7. **`exec = 1` on the executing clock of every instruction**, `NOP`, `HLT` and undefined bytes
   included. Data fields (`opa`, `wdata`, `src`) that nothing qualifies are don't-care.

The step semantics, including which clock is the executing one, are pinned down in
`ISA-ingot4x-step-model.md`.

Oracle-identical Level 1 composition: four `ram-reg-chip` bricks, one per bank, `chip_select = Any`,
`src_latch = Broadcast`. A faithful 16-chip system uses `Id(0..3)` per bank and `Selected`.

### 5.3 The MCS-4 support chips as bricks

Names are those of ING05. All are parameterised; "new" means no code exists today.

| Brick | Behaviour | Parameters | State (flops) | Today |
|---|---|---|---:|---|
| **`port-latch`** | 4-bit output latch with reset and write strobe, plus an input read path | `width` (4), `has_input`, reset value | 4 | **new** (`datapath::register` is the builder) |
| **`rom-cut`** | **a contract, a reference model and an assumption id, with no rung**, defined once in `code/programs/rust/brick-proofs/contracts/rom-cut.md` (ING05 4.1; id `cut.rom.function-of-address`, proposed). This chip's deployment adds: the read is combinational (`gate.memory.external-rom-combinational`) and unprogrammed words read `0x00` (the deployment's image says so) | `addr_bits` (8..12), `data_bits` (8) | 0 | new as a named item; the behaviour exists as the `TopCpu` slice |
| **`rom-image`** | a small ROM *built from our gates* from an image, same port as `rom-cut`, for tiny on-die programs | `addr_bits`, image | 0 flops, logic | **new** |
| **`rom-port-chip`** | a ROM (`rom-cut` or `rom-image`, 256 bytes) + a `port-latch` pair + page select (`A3`) and ROM-chip select from `src[7:4]` | `chip_id`, `rom` source | 4 (+1 select flop with `Id(n)`) | **new** (composition) |
| **`ram-flops`** | the storage: a flop array that **implements `sram-port`**, the on-chip memory cut with a stated read/write contract (`sram-port`'s alternative implementation is an external macro) | `words`, `bits` | `words*bits`, **with reset** | **new** (`datapath::regfile` is the nearest builder) |
| **`ram-reg-chip`** | 4 registers x (16 main + 4 status) nibbles, an address latch (`src`: 6 bits), a 4-bit output `port-latch`, `cm_ram` and chip select | `chip_select`, `src_latch`, `storage` | 324 + 6 = **330** (+1 select flop with `Id(n)`) | **new** |
| **`shift-register`** (w = 10) | a 10-bit serial-in shift register with parallel and serial outputs, clock enable; with a 4003-style pin adapter | `width` (10) | 10 | **new**, cheap; also needed by ING01's UART/SPI and the GPU |
| **`bcd-adjust`** (w = 4) | the `DAA` unit | width 4 | 0 | **new** |
| **`onehot-encode`** (n = 4, err = 15) | the `KBP` unit | n, error code | 0 | **new** |

`shift-register` is optional for Level 1 and required only for a display demo (section 11).

### 5.4 Block-to-brick map for the core

"Reuse" names later users: **8** Ingot-8, **8M** the Ingot-8M MCU, **51M** Ingot-51M, **G** the GPU
branch, **4M** Ingot-4M (section 11). Per the owner's ruling the **ALU, decoders and `acc-cy` are
chip-local**; no `alu-slice` extraction is planned by this spec.

| Block of Ingot-4X | Brick or chip-local | Exists today? | Parameters | Reused by |
|---|---|---|---|---|
| 4-bit ripple adder, full adder, incrementer, decrementer, `is_zero`, `equals_const` | kit builders (`hnl-builder::datapath::arith`) | yes (builder; their claims are new work, ING05) | width 4 | 8, 8M, 51M, G |
| ALU (add, sub, inc, dec, rotate, `TCS/TCC/DAC`, B-source mux) | **chip-local** (`alu.rs` today) | yes, grows | width 4 | none (Ingot-8 builds its own) |
| `DAA` | `bcd-adjust` brick | **new** | w = 4 | 8M, 4M |
| `KBP` | `onehot-encode` brick | **new** | n = 4, err = 15 | 4M |
| register file R0..R15, two write ports + second read mux | kit `regfile` | yes; grows a read port | 16 x 4, 2 write, 2 read | 8, 8M, G |
| accumulator + carry | **chip-local** (`acc-cy`) | yes, grows | 4 | none |
| program counter + incrementer | kit `up_counter` + chip load mux | partly | W = 8..12 | 8, 8M |
| return stack | kit `stack` | yes | depth 3, width W | 8 (depth 7), 8M |
| fetch phase, `IR`, `HALTED`, `core_en` gate | **chip-local** (ING01 `seq-fsm` later) | yes, grows | 3 phases | 8, 8M |
| instruction decoder | **chip-local** (`decode-pla` from `isa-table` later) | yes, grows | the 4004 table | none |
| `JCN` condition (`TEST` polarity) | chip-local | yes | polarity | none |
| `FIN` address mux | kit `mux_tree` | yes | W | all |
| `cbus4` master + `DCL` latch + decode | master chip-local; the **`cbus4` brick, monitor and claim are ING05's** | **new** | opa, src width | 4M |

### 5.5 Where things live (ING00 section 9.3)

- **Kit and bricks:** ING05 owns the kit crates and names them; **`brick-models`** holds every
  reference model (`ram-model`, `port-model`, `rom-model`, `cbus4-model`) on `BvDomain`. This spec
  does not place models.
- **Chip crates**, siblings of Ingot-4's: `ingot4x-isa`, `ingot4x-netlist`, `ingot4x-proofs`.
  They depend on the kit and on bricks, **not on `ingot4-netlist`** (a chip-to-chip dependency is not
  covered by ING00 9.3), so the regfile/stack/pc extraction (an ING05 slice) comes before K2.
  Ingot-4's proofs must stay green through that extraction.

---

## 6. Microarchitecture deltas against `ingot4-netlist`

Reference: `src/top.rs` and `src/{alu,acc,regs,pc,stack,decoder}.rs`.

| Piece | Verdict | Detail |
|---|---|---|
| Register file (`regs.rs`) | **reused**, one read port added | two write ports already serve `FIM`; `INC`/`ISZ` add a write-data source |
| PC (`pc.rs`), return stack (`stack.rs`) | **reused as is** | `JIN` and `ISZ` use existing load paths |
| ALU (`alu.rs`) | **grows** | `DAC`, `DAA`; B source gains `rdata`; "13-15 reserved = HOLD" is retired, so the ALU's block proofs are re-issued |
| `acc-cy` | **grows** | `STC`; `DAA` carry rule `CY OR cout` |
| Decoder | **grows** | from 21 to 47 defined terms (46 + `HLT`); `0x2_` odd and `0x3_` stop being `NOP`; the I/O family keyed by `opa` |
| Fetch/phase (`top.rs`) | **grows** | phase gets a third value for `FIN`'s data clock; `rom_addr = fin_clock ? {PC[W-1:8],R0,R1} : PC` |
| **`core_en`** | **new, added now** | a clock-enable input: `run = NOT halted AND core_en`; with `core_en = 0` **every state flop holds** (the same gating style as `HALTED`, PF46d 4.2: gate the write enables, never the clock). **Tied high in Level 1.** It is part of the netlist from the first Ingot-4X build so that Level 2's multi-clock machine cycle (ING06) does not change the core's netlist hash later. The refinement includes it: the ISA step for `core_en = 0` is the identity with consumed 0, like `halted` |
| `ISZ`/`INC` | **new path** | a 4-bit incrementer on the register read port, `is_zero`, `JCN` target logic |
| `cbus4` master | **new** | strobes decoded from the I/O family, `wdata = ACC`. `SRC` reads a *pair* (two registers) in one clock, so the register file gets a **second read mux** (4 x 16:1, about 60 `MUX2`); the same port serves `FIN` (needs `R0`,`R1` while the opcode names `Pp`) and `JIN`. Master-side rule: no `cbus4` output and no `rom_addr` depends combinationally on `rdata` (5.2) |
| `DCL` | **new** | 3 flops from `ACC[2:0]`; decode to `cm_ram[3:0]` in one replaceable block (F5) |
| Debug peek (PF46 7.4) | **kept** | extended with a space select (section 9) |
| Reset | **kept** | asynchronous, every flop |

**The FIN question, answered directly:** the existing one-byte-per-clock model does **not** support
`FIN` as is; it needs the third clock kind above. The rest of the model survives.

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
| fetch phase (2 bits) + `IR` | core | 10 | 10 |
| `DCL` latch | core | 3 | 3 |
| **Core total** (`core_en` is an input, no flop) | | **133** | **117** |
| (Ingot-4 v1, PF46 section 5) | | 129 | 113 |

Bricks (flops each), **Level 1, `single-chip-per-bank` reference system**:

| Brick | Count | Flops each | Total |
|---|---:|---:|---:|
| `ram-reg-chip` (4 x 16 main, 4 x 4 status, 4 output, `src` latch 6; `Any`, `Broadcast`) | 4 | 330 | 1,320 |
| ROM-port `port-latch` (the oracles' single `rom_port`) | 1 | 4 | 4 |
| **System total (W=12)** | | | **1,457** |

Cross-check against the oracle (reviewer-confirmed arithmetic): 1,428 (07d2) = 64 + 5 + 12 + 38 +
1,296 + 8 (selectors) + 4 + 1. Ours differs by the fetch state (+10), the `DCL` width (+1) and the
`src` latches now per RAM brick (4 x 6 instead of one shared 6, +18). A faithful `Id(n)`/`Selected`
system adds one select flop per RAM chip and per ROM-port chip. The pin-side `sync2` stages (3.5)
add 2 flops for `TEST` and 8 for a 4-bit `RDR` port in a wrapper. **The honest number is what Yosys
`stat` reports** (section 8).

RAM options:

| Option | RAM flops | Notes |
|---|---:|---|
| **R4** four `ram-reg-chip` on die (oracle-identical) | 1,320 | the Level 1 reference system, for simulation and FPGA |
| **R1** one `ram-reg-chip`, `banks = 1` | 330 | `DCL` ignored; corpus restricted to bank 0 by a **profile guard** (slice K4); first silicon (Ingot-4M) |
| **R0 / external** | 0 | needs pins (section 9) or Level 2 |

---

## 8. Area estimate (method; Yosys decides)

**Method.** Count flops and logic cells, price them with `sky130_fd_sc_hd` areas, compare with the
Tiny Tapeout tile. The figures are from general knowledge of that library and must be replaced by
`yosys synth; stat` output (slice Z1). **Re-verify tile size and pin counts against current Tiny
Tapeout documentation before any commitment** (PF46 7.2).

- `dfxtp_1` about 20 um2, `dfrtp_1` (async reset) about 25 um2, `mux2_1` about 11 um2,
  `nand2_1` about 3.75 um2. A 1x1 tile is on the order of 0.018 mm2 at roughly half to two thirds
  utilisation.
- **Core.** PF46's 113 to 129 flops are about 1 to 2 tiles. Ingot-4X adds 4 flops, a second
  register-read mux (about 700 um2), the `INC/ISZ` incrementer and zero detect (about 15 cells),
  `DAA` (about 25), `KBP` (about 12), the `FIN` address mux (about 130 um2), about 30 decode terms,
  the `cbus4` strobes and the `core_en` gating (about 45 cells). **+250 to +400 cells, +15 to
  +25 %**: still about **1 to 2 tiles**.
- **One `ram-reg-chip`.** RAM flops **need reset** (the oracles reset RAM to zero; determinism, PF46
  Q5), so each of 324 is a `dfrtp` (25) plus an enable `mux2` (11), about 36 um2: about 11,700 um2;
  read muxes (64:1 x 4 bits is 252 `MUX2`, about 2,800 um2; status 16:1) and write decode add 3,000
  to 4,000. **About 16,000 um2 (about 15 % above an unreset estimate), roughly 0.9 tile of cell
  area, 1.2 to 1.7 tiles placed.** Four of them: **5 to 7 tiles**, which is why the oracle-identical
  RAM is a simulation/FPGA configuration and not the first silicon.
- **`rom-image`** of 64 bytes: a few hundred cells; 256 bytes, 1,000 or more.
- **`shift-register` (w=10)**: negligible.

Reported results will be recorded here by slice Z1.

---

## 9. Pin map options for Tiny Tapeout (8 in, 8 out, 8 bidirectional)

| Option | Level | Idea | What fits | What moves off chip |
|---|---|---|---|---|
| **P1** | 1, window | PF46 section 7.3 map: `ui_in` = ROM byte, `uo_out` = `PC[7:0]`, `uio[3:0]` = `ACC`/peek, `uio[4]` `CY`, `[5]` `HALTED`, `[6]` `PHASE`, `[7]` `TEST` in. RAM (R1) and ports **on die**, observed through an extended peek. **TEST caveat:** tie it **high** when unused (3.5); PF46's "tie low" would make every `JCN` bit-0 condition fire | W=8: programs up to 256 bytes (a profile: `FIN`, `JIN`, `ISZ`, `JCN` stay in page; `JUN`/`JMS` truncated); no free pins | ROM only |
| **P2** | 1, full PC | `ui_in` = ROM byte, `uo_out` = `PC[7:0]`, `uio[3:0]` = `PC[11:8]` (out), `uio[4]` `TEST` in (tie high), `[5]` `HALTED`, `[6]` `PHASE`, `[7]` serial debug. While `HALTED`, `uo_out` shows `R[ui_in[3:0]]`, `CY` and a space select | the full 12-bit address; RAM R1 on die | ROM; live `ACC`/`CY` (peek only) |
| **P3** | 2 | `uio[3:0]` = `D0-D3`, `uo_out[0]` `SYNC`, `[1]` `CM-ROM`, `[5:2]` `CM-RAM0-3`, `ui_in[0]` `TEST`, `rst_n` `RESET`, `clk`; optionally two phase outputs | fits easily: 11 signal pins plus clock and reset; PC goes out as three nibbles | ROM, RAM and ports off die (RP2040/FPGA emulating 4001/4002/4003 at slow clocks) |

Two conclusions. With the parallel Level 1 interface, external ROM **and** external RAM do not fit
(8 data + 12 address use 20 of 24); the pin-efficient route to a full external-memory system is
**Level 2**. And the **smaller silicon** for a full system is therefore Level 2 (core only on die,
about 1 to 2 tiles); Level 1 silicon is a *window* (P1/P2) with one RAM bank.

---

## 10. Verification plan (VER18 terms; never "proved")

Rungs follow ING00 3.1: `tested < bounded(N) < exhaustive < checked`; hardware stops at `checked`.
Brick-level proof templates, sabotage sets and claims belong to ING05; the table below states what
**this chip needs** from each brick and what rung is expected.

### 10.1 What each brick must supply (cited, not re-checked here)

| Brick | Method (ING05 owns the template) | Rung | Sabotage |
|---|---|---|---|
| `port-latch` | exhaustive (4 data, strobe, reset, read) | `exhaustive` (`domain: full`) | stuck bit, strobe ignored, reset ignored |
| `bcd-adjust` | exhaustive (`ACC` 4 x `CY` 1), SAT agreement | `exhaustive` | wrong threshold, carry cleared |
| `onehot-encode` | exhaustive over 16 inputs | `exhaustive` | one table entry wrong |
| `rom-image` | exhaustive over the address space | `exhaustive` | one byte flipped |
| `rom-cut` | **assumptions** (`cut.rom.function-of-address`, defined in `brick-proofs/contracts/rom-cut.md`, and `gate.memory.external-rom-combinational`) discharged for a deployment by a port-cut statement; **not a checked result and no rung** | none | n/a |
| `ram-flops` / `ram-reg-chip` | `step-equiv` by SAT on the whole brick: write-then-read, status vs main isolation, address latch, bank/chip select, `src_latch` modes; an **inductive invariant** (reset state all zero; no aliasing). **Size caution:** 324 state bits is about **5x** the 64-bit register file that runs today, not "comparable". **Fallback if the monolithic miter exceeds budget: a symbolic-address argument per word** (check one arbitrary word's behaviour with a symbolic address and show other words unaffected), plus the instance-size SAT at a reduced instance | `checked` at *exactly the instance checked* | stuck address bit (aliasing), status/main swap, write enable on read, chip-select ignored, `Selected` latch broadcast |
| `shift-register` (w=10) | exhaustive (state 10 bits plus inputs) | `exhaustive` | off-by-one shift, wrong end |
| `cbus4` | **"checked" here covers:** the protocol monitor (strobes one clock wide; `exec` qualifies `cm_*`; master outputs independent of `rdata`; `rdata = OR` of slaves with unselected slaves driving 0) checked against the brick's reference master/slave models by miter, at the stated parameters. It does **not** cover any real slave or core instance, which cite the claim, and slave purity on a deployed slave remains an assumption | `checked` (monitor vs models) | a slave whose `rdata` depends on `wdata` in a read (caught by the structural check `check_cbus4_slave` and by the simulator replay, **not** by the monitor); a master output that depends on `rdata`; an unselected slave driving non-zero |

### 10.2 Chip level: cite the bricks, check the rest

- **Block proofs** for chip-local logic: the extended decoder (all 256 bytes, `exhaustive`), the
  extended ALU (`domain: full`), `acc-cy`, the `FIN` address mux, the `cbus4` master strobes.
  **Slice P1 gets a Sonnet review** (a Haiku template run is not enough for decoder and ALU claims).
- **Per-opcode-class miters** (VER18 11.2 fallback): `K0 / K1 / FIN / SRC-DCL / RAM-read /
  RAM-write / port`.
- **Reset proof**, both forms, over the new core flops and the `DCL` latch; each brick's reset is
  cited.
- **Invariants:** stack pointer != 3 (unchanged); **`phase != 3`**; `fin_clock` implies PC enable
  off; `phase` and `IR` consistent; **profile-specific:** in `single-chip-per-bank`, `cm_ram` is
  one-hot or zero; in `published`, `cm_ram` may be multi-hot, so this invariant is not asserted
  there (and `rdata` is the defined OR, 5.2).
- **Whole-CPU refinement** (VER18 5.6): the core with its slaves **cut** refines an extended
  `ingot4x-isa` step model (semantics pinned down in `ISA-ingot4x-step-model.md`),
  `step(state, byte0, byte1, fin_byte, rdata, test, core_en) -> (state', io)`, a stuttering
  refinement with `K = 2` for two-byte instructions and for `FIN` (clock 2 observed on `rom_addr`).
  **`core_en` is part of the claim:** with `core_en = 0` the step is the identity (state holds,
  consumed 0, one clock), as for `halted`. Slaves enter only as their contracts.
- **Composition proof** (the first, section 11): core `o` bricks, with brick models in place of the
  cut ports, refines a Warrant machine "ISA step o memory/port machines". Its assumptions are
  exactly the cited brick claims plus the cut-port contracts. Rung `checked`, at the parameters
  checked.

### 10.3 Three-way lock-step on the full-ISA corpus

Programs we write ourselves; no third-party ROM images. They live in
`code/specs/data/ingot4x/corpus/` as assembler source plus generated hex and expected state, with
`gen` and `check` binaries (ING00 4.4).

| Class | Programs |
|---|---|
| Every instruction, every operand | one program per opcode family over all 16 register or immediate operands; `LDM`/`BBL` all 16 values; `INC` wrap at 15 with `CY` unchanged |
| `KBP` | all 16 inputs |
| `DAA` | all 32 `(ACC, CY)` combinations, table-driven using `FIN` over a ROM table (also exercises `FIN`) |
| `DAC`, `IAC`, `TCS`, `TCC`, `STC`, `CMC`, `RAL`, `RAR` | all `ACC` x `CY` values |
| `ISZ` | wrap through 16 iterations; **crossing cases at `0x0FE` and `0x0FF`** (the instruction straddling the page boundary and its target page); `0x0FD` is the in-page **control** |
| `JCN` | every condition code with `ACC` and `CY` sweeps; at `0x0FE` and `0x0FF`; `C = 0x1`/`0x9` (TEST, tagged `oracle-vs-published`, F6) |
| Page boundaries | `FIN` and `JIN` at `0x0FF` and `0x1FF` (next page; the oracles agree since #21593, F1); `FIN` at `0x0FE` (agree). **Nothing at `0xFFF`** (the PC would leave 4 KiB, F8): any such program is tagged F8 and excluded from the three-way claim |
| Stack | 3-deep `JMS`; **4-deep `JMS` and `BBL` on an empty stack, tagged `oracle-vs-published` (F17)**; combined with `JUN` |
| RAM | an address-derived pattern to all 256 main and 64 status nibbles in each bank 0..3, read back, no aliasing; `SRC` with `[7:6]` set (F2); `DCL` with `ACC` 0..15 (F5); `WMP` in all four banks; `WRR`/`RDR` loop-back (F4) |
| **`ram-src-dcl-order`** | **`SRC`, then `DCL`, then `WRM/RDM/WRn/RDn/WMP`**, and the reverse order `DCL`, `SRC`, `WRM`, all four banks, to expose `Broadcast` vs `Selected` latching (F18); tagged `oracle-vs-published` |
| `ADM`, `SBM` | with carry in set and clear, over a sweep |
| Illegal bytes | `0x02..=0x0F`, `0xFE`, `0xFF`: netlist-only checks against the ISA model |
| Existing | G1-G7, G5e, U1-U3 (PF46 10.3) must still pass |

The lock-step trace tuple is extended (slice C2, F16) with `dcl`, the selected RAM address (`src`),
a digest of main and status RAM, the four output latches and the ROM port. For each program the
harness reports `agree`, `oracle-disagreement` or `oracle-vs-published`.

### 10.3.1 State-randomised differential fuzz (an acceptance item of O1 and K1)

07d2's 256-first-byte differential missed F1; a reviewer's randomised fuzz found it immediately. So
the **oracle ledger slice O1 and the ISA-model slice K1 both include** a differential fuzz that runs
the behavioural oracle, the gate-level oracle **and the `ingot4x-isa` model** on random ROMs and
**random initial states**: PC forced to `xFE` and `xFF` (and the other page ends), the stack, RAM,
status, ports and registers seeded through the oracles' restore/field interfaces, step limit fixed
identically for all three (PF46 10.1). **Common-mode limit:** `TEST` asserted (pin = 0), `RDR` from real
pins and the illegal bytes cannot be voted by the oracles (they model none of them); those are
judged **only by the ISA model** and the unit checks.

### 10.4 Mutation controls

Existing: `cpu-lockstep/src/mutation.rs` and `ingot4-oracles/src/mutants.rs`. New: for every new
chip block, every single-gate edit of the cone of `Bad` (VER18 12.4.2) is caught or shown
equivalent by the same engine; a bad-`KBP`-entry mutant is caught by the `KBP` corpus program; an
aliased RAM mutant by the pattern program within its first read-back; a `Selected`-for-`Broadcast`
swap by `ram-src-dcl-order`. The harness must fail within the first affected instruction.

### 10.5 When the two oracles disagree

1. The harness stops at the first divergence, prints both traces and the last 5 instructions, and
   classifies it.
2. It is recorded as a numbered finding in 3.2 and as an `OBSERVED:` test (ING00 9.5) pinning both.
3. The owner decides using external documentation; the oracle is corrected in its own reviewed PR
   (as was done for F1, #21593), and the corpus tag is removed.
4. Until then the netlist follows the reading stated in 3.2 and the programs stay out of the claim.

---

## 11. Ingot-4M: the planned first microcontroller

**Ingot-4M** = Ingot-4X + `rom-port-chip` (built with `rom-image` or `rom-cut`) + one
`ram-reg-chip` + `port-latch` ports + optional `shift-register`, on one die, **polled I/O, no
interrupts** (the 4004 has none; ING01 5.1 makes the same choice for Ingot-8M). **Status: planned
follow-on to Ingot-4X.** The owner has decided the build order between Ingot-4M and Ingot-8 does
not matter and that both are built. It is assembly of bricks plus a top wrapper.

```
        +-------------------------- Ingot-4M ---------------------------+
 ui_in-->| input port-latch (RDR reads pins via sync2)                   |
uo_out<--| output port-latch (WRR/WMP drive pins)    Ingot-4X core      |
  uio<-->| shift-register w=10 (serial / display)  rom-port-chip (64-256 B) |
         |                                  ram-reg-chip x1 (R1)         |
         +---------------------------------------------------------------+
```

### 11.1 What Ingot-4M checks and demonstrates

- **Brick reuse.** `rom-port-chip`, `ram-reg-chip`, `port-latch`, `shift-register`, `cbus4`, `regfile`
  and `stack` are each cited, by brick claim, by a second consumer; Ingot-8 and Ingot-8M later cite
  the same claims where parameters match (and re-check where they do not, ING01 4.3).
- **The first composition proof** (10.2): core plus memory and port bricks on `cbus4` refines
  "ISA step composed with memory/port machines". Unlike Ingot-8M's peripherals (ING01 5.1 records an
  oracle gap), the 4004 bricks have **independent historical oracles** for RAM, status, output
  latches and the port, so `ram-reg-chip` and `port-latch` are judged by separately written code.
- **Tiny Tapeout fit.** Tight: core 1 to 2 tiles, `ram-reg-chip` 1.2 to 1.7, a 64-byte ROM about 0.3:
  **about 3 to 4 tiles** (estimate, section 8; Yosys decides). With ROM on die, `ui_in`, `uo_out`
  and `uio` can all be I/O pins; the input pins pass a `sync2` stage.
- **Demos.** Blink (output latch toggled by an `ISZ` delay loop), read a button (`RDR`), a BCD
  counter on seven-segment digits (`DAA`, `WMP`), a keypad scan (`KBP`), a key-and-display loop with
  `shift-register`.
- **Not given.** No UART, timer or interrupts (Ingot-8M and later); 4-bit data; programs in
  assembly or Nib (Nib `static` to RAM is a compiler task, section 12).
- **Silicon profile** is R1 (one RAM bank); area and shuttle cost are an owner matter.

---

## 12. Software story

- **Assembler:** `intel-4004-assembler` targets every Level 1 instruction except the 15 mnemonics of
  F14; slice A1 adds them and the `ISZ` page check (F15). Programs assembled today run unmodified.
- **Nib / IIR route** (ING02, ING03): the 4004 backends use the Ingot-4 subset plus
  `SRC/RDM/WRM/DCL/WR_n/RD_n` for module globals. After Ingot-4X those have hardware. **Bank
  encoding hazard (F5):** the backend's `LDM bank; DCL` with `bank = slot / 64` uses code 3 for the
  fourth bank, correct only on the oracles' `DCL`. Slice O4 changes it to the published codes
  `0/1/2/4` **in the same PR** as any oracle `DCL` correction (decided by the owner; default: not
  corrected). **Which statics could move to RAM** (PF46 Tier C note): statics beyond the free
  registers, and arrays; a compiler change (ING02 slice), not hardware.
- **Packager:** Intel HEX loads unchanged into any `rom-cut` model.
- **Backend profile:** the ING01 6.5 profile for `Ingot-4X` lists all 46 instructions; the
  `isa-table` for it is data checked against the decoder (ING01 4.4).

---

## 13. Slice plan

One PR each. **Size:** S under a day, M a few days, L a week or more. **Model:** H = Haiku
(mechanical), S = Sonnet (design-heavy). **GPU:** can it run in parallel with the Ingot-G1 branch.
Collision points with the GPU branch are shared kit crates (`hnl-builder`, the brick-claim format),
`cpu-lockstep`, and workspace registration: serialise kit changes; chip crates are free.

### 13.1 Oracle ledger and corrections (independent; start immediately)

| Slice | Content | Acceptance | Size | Model | GPU parallel |
|---|---|---|---|---|---|
| **O1** | Oracle fidelity ledger: `OBSERVED:` tests pinning F1 to F8, F17, F18 (both oracles side by side, in a test-only location), **plus the state-randomised differential fuzz of 10.3.1** | every finding has a test that fails if either oracle changes; F1 is fixed (#21593), so the fuzz's sensitivity to it is shown by a planted defect (`ISA-ingot4x-step-model.md` section 10); F17, on which the oracles agree, is pinned by a directed test | M | S | yes |
| **O2** | Owner decisions on X1 to X8 recorded against the primary PDF | section 3.2 and 3.4 updated | S | S (owner input) | yes |
| **O3** | **Oracle corrections after O2:** the gate-level `FIN`/`JIN` next-page fix (X1 settled; done, #21593); a `DCL`/`SRC`/stack change **only if the owner chooses** | the O1 test for F1 expects "agree"; 07d2 updated | S | S | yes |
| **O4** | **Backend bank encoding** `0/1/2/4`, landing in the same PR as any `DCL` oracle correction (so the backend never targets a convention that no longer exists) | backend output runs on the corrected oracle | S | S | yes |
| **O5** | **F10 doc fix** in `intel4004-encoder` (`JUN 0x000` is not recognised as a halt) | docs and tests agree with the oracles | S | H | yes |
| **A1** | Assembler completeness: the 15 missing mnemonics, `ISZ` page check, round-trip over all defined bytes against both oracles' decode | `assemble(disassemble(x)) == x`; cross-page `ISZ` rejected | S | H | yes |
| **A2** | **`isa-table` for the 4004** (data; checked against the hand decoder, the assembler and the corpus coverage report) | table and decoder agree on length and implemented-ness for all 256 bytes | M | S | yes |

### 13.2 Bricks: pointers to ING05

Brick slices are owned by ING05; the ids below are placeholders being renumbered
(`TODO(ING05)` marks each). Order: the contract and claim format first, then the leaf bricks, then
extraction, then `cbus4`.

| ING05 slice | One-line description | Needed by |
|---|---|---|
| TODO(ING05) | brick contract and claim receipt format, `brick-models` crate scaffold | everything below |
| TODO(ING05) | `port-latch` and `port-model` | K2, K3, 4M |
| TODO(ING05) | `rom-cut` (contract, model, assumption id), `rom-image`, `rom-port-chip` | K3, 4M |
| TODO(ING05) | `sram-port`, `ram-flops`, `ram-model`, `ram-reg-chip` (with `chip_select` and `src_latch` parameters) | K3 |
| TODO(ING05) | `shift-register` (w=10) and its 4003 pin adapter (optional for Level 1) | 4M display demo |
| TODO(ING05) | `bcd-adjust` (w=4) and `onehot-encode` (n=4, err=15) | K2 |
| TODO(ING05) | extraction of `regfile`, `stack`, `up_counter` wrappers to kit bricks, Ingot-4 proofs kept green | K2 |
| TODO(ING05) | `cbus4` brick, protocol monitor, `cbus4-model` and claim (signals per ING04 5.2) | K2, K3 |

### 13.3 Chip assembly, corpus, lock-step, proofs

| Slice | Content | Acceptance | Size | Model | GPU parallel |
|---|---|---|---|---|---|
| **K0** | **`ISA-ingot4x-step-model.md`**: the written step-model spec for `ingot4x-isa` (state, `step` signature incl. `fin_byte`, `rdata`, `core_en`, `io`, halted/illegal/page rules), before any K1 code. That file is where the step semantics are pinned down | reviewed; matches this spec | M | S | yes |
| **C2** | **Lock-step trace extension** (RAM digest, status, ports, `dcl`, `src`), old tuples stay valid. **Comes before C1 and K3** | a deliberately aliased RAM is caught within its first read-back | M | S | no (shared `cpu-lockstep`) |
| **K1** | `ingot4x-isa`: the 46-instruction model on `BvDomain`; **acceptance includes the state-randomised fuzz of 10.3.1** | concrete and symbolic; unit tests against both oracles over all defined bytes; fuzz clean except tagged findings | L | S | yes |
| **K2** | `ingot4x-netlist` core: decoder, ALU ops, second register read, `INC`/`ISZ`, `FIN` clock, `DCL`, `core_en`, `cbus4` master | block tests; core runs G1-G7 unchanged | L | S | yes |
| **C4** | **Lock-step port-environment adapter** for F4: a model of the loop-back port and RAM environment so oracles and netlist see the same `RDR` | `WRR`/`RDR` programs agree | S | S | no (shared) |
| **K3** | System top, Level 1: core + 4 `ram-reg-chip` + `rom-port-chip` + ports, W=12 and the W=8 window; TT wrappers P1/P2 (with `sync2` and the tie-high TEST note) | netlist validates; sim runs | M | S | yes |
| **K4** | **W=8 profile guard**: the harness rejects (as a harness error) programs that leave the 256-byte window or use banks other than 0 on the R1 profile | guard test | S | H | yes |
| **C1** | Full-ISA corpus (10.3) as `.asm` + `gen`/`check`; expectations from the behavioural oracle, cross-checked on the gate-level one, tagged per 3.2. **Page-end programs (F1, `ISZ`/`JCN` at `0x0FE/0x0FF`) are Sonnet; the rest Haiku** | every program assembles; `check` fails on drift | L | H + S | yes |
| **C3** | Three-way run; reports `agree` / `oracle-disagreement` / `oracle-vs-published`; **confirms the runner normalises the oracles' differing `JCN` strings** | corpus agrees three ways except tagged programs | M | S | no |
| **P1** | Extended decoder and ALU block proofs (exhaustive + SAT, calibrated). **Sonnet review required** | `domain: full` for the 256-byte decoder | M | H + S review | yes |
| **P2** | Reset proof (both forms), invariants incl. `phase != 3`, per-class miters | UNSAT with accepted certificates, sabotage SAT | M | S | yes |
| **P3** | Whole-CPU refinement against `ingot4x-isa`, slaves cut, **including `core_en`** and `FIN` | `checked`, mutation sweep as VER18 12.4.2 | L | S | yes |
| **P4** | Composition proof: core + brick models refines the system machine; cites brick claims | `checked` at the parameters checked | L | S | no |
| **P5** | Mutation controls for every new chip block | each caught or shown equivalent | M | H | yes |

### 13.4 Hardware path, microcontroller, Level 2

| Slice | Content | Size | Model | GPU parallel |
|---|---|---|---|---|
| **Z1** | Verilog write-out, Verilator lint, Yosys `stat`: record real flops, cells and tile fit in section 8 | M | H | yes |
| **M1** | Ingot-4M top (section 11), demo ROM images (blink, button, BCD counter), composition proof reuse | M | S | yes |
| **L2** | ING06: the Level 2 bus spec and its `nibble-bus-adapter` (owned there) | L | S | yes |

Suggested order: O1, A1, O5 first; O2 then O3/O4; the ING05 brick slices (contract first) in
parallel with K0; C2 before C1/K3; K1; K2; K3, K4; C1; C4; C3; P1 to P5; Z1; M1 and L2.

---

## 14. Open questions for the owner (defaults recorded)

| # | Question | Recorded default | Owner decision |
|---|---|---|
| **Q1** | **Name.** | **Settled (owner, 2026-12-15): Ingot-4X.** The product name carries no "4004" or other third-party mark; a routine name search happens with the tape-out metadata |
| **Q2** | Which level first? | Level 1, **plus the `core_en` hook in the core now** |
| **Q3** | Ship the TT die with `HLT` (`0x01`) enabled? | `HLT` on |
| **Q4** | RAM: on die oracle-identical (R4), one bank (R1), or external via Level 2? | R4 for simulation and FPGA; R1 for first silicon |
| **Q5** | Tiny Tapeout PC width and pins (W=12 costs 12 address pins) | P1 with W=8 |
| **Q6** | Resolve the X items against the primary documentation (X2, X3, X5 confirm; X6, X7, X8 open) | as 3.4; until then the netlist follows the behavioural oracle on F1 and the published polarity on `TEST` |
| **Q7** | Do the oracle crates get corrected? | Keep the oracle `DCL`, `SRC` chip select, port loop-back and stack ring as the named `single-chip-per-bank` profile; **correct only F1** (gate-level). If `DCL` is ever corrected, the backend bank encoding changes in the same PR (O4) |
| **Q8** | Chip crates: siblings or a profile in `ingot4-netlist`? | sibling `ingot4x-*` crates |
| **Q9** | `onehot-encode`: kit brick or chip-local? `shift-register` in scope for Level 1? | kit brick; `shift-register` optional until a display demo |
| **Q10** | `cbus4` chip select: model the 4 chips per bank or keep 4 x 1? | 4 x 1 (matches the oracles), with `chip_select` and `src_latch` parameters so Level 2 can use 16 chips and `Selected` |

---

## 15. Non-goals

- No electrical, pinout or cycle-level equivalence with vintage parts (Level 3 excluded).
- No interrupts, no program RAM (`WPM` is a no-op), no self-modifying code.
- No claim above `checked` for hardware; brick claims hold at the parameters checked, not above.
- No third-party ROM images in the corpus.
- No edits to `intel4004-simulator` or `intel4004-gatelevel` as part of the netlist work; corrections
  are separate, owner-approved PRs (O3, Q7).
- Product pages, `info.yaml` and tape-out metadata use the name Ingot-4X and describe the chip as
  "4004-instruction-set compatible", never as a 4004.
