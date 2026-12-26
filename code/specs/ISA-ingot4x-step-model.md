# ISA-ingot4x-step-model - the Ingot-4X ISA step model (the specification side of the refinement check)

**Status:** Draft. Written before the code (ING04 slice **K0**, issue #21600; epic #20816; chip
issue #21427). The crate it specifies is `code/packages/rust/ingot4x-isa` (slice **K1**,
issue #21601), which does not exist yet. Nothing here has been run as `ingot4x-isa` code.
**Source of truth:** `ING04-ingot-4x.md`. Where this document and ING04 disagree, ING04 wins.
Places where ING04 is silent, ambiguous or out of date are listed in section 13, not settled
quietly in the text.
**Reads with:** ING04 sections 3 (oracle findings and profiles), 4 (instructions), 5.2 (`cbus4`),
6 (microarchitecture), 7 (state) and 10 (verification); `ISA-ingot4-step-model.md` (the 21-opcode
precedent, whose structure this follows); `ISA-ingot8-step-model.md` (the second precedent, for
the "state in, bus effects out" shape); VER18 sections 5.6 and 12.4; VER31 (status words).
**Name:** Ingot-4X. It is "4004-instruction-set compatible"; the product name carries no
third-party mark (ING04 section 15).

---

## 1. What this is, in one paragraph

There is one definition of what an Ingot-4X instruction *does*. It is a function

```text
  step : (state, byte0, byte1, fin_byte, rdata, test, core_en) -> (state', io)
```

written **once**, against the `hw_proof::BvDomain` trait. Run in the `Concrete` domain it is an
executable model (64 states per call, bit-sliced). Run in the `Symbolic` domain it builds an AIG,
which the whole-CPU miter will XOR against the netlist (ING04 section 10.2, slice P3). Program
ROM, data RAM and ports are **not** in the core state. They appear only as the bytes and the
nibble the outside world returned (`byte0`, `byte1`, `fin_byte`, `rdata`) and as the requests the
core sends out (`io`, the `cbus4` signals).

```text
                         +-------------------------------------------+
   state  -------------->|                                           |----> state'
   byte0   ROM[pc]     ->|   step<D: BvDomain>   (one definition)    |----> io   (cbus4: exec, src_strobe,
   byte1   ROM[pc+1]   ->|                                           |          src, cm_rom, cm_ram,
   fin_byte ROM[fin]   ->|                                           |          opa, wdata)
   rdata   (cbus4)     ->|                                           |----> consumed, clocks, done_1, tag
   test    (TEST pin)  ->|                                           |
   core_en             ->|                                           |
                         +-------------------------------------------+
                              |                              |
                     D = Concrete                       D = Symbolic
              executable, lock-stepped              AIG, bit-blasted for the
              against the two oracles               miter against the netlist
```

RAM, ports and the `SRC` address latch are modelled a second time, outside the core, as a small
**memory environment** (section 4). Core plus environment is what the two 4004 oracles describe,
so that pair is what gets compared with them.

```text
      +--------------------- system model (lock-step, fuzz) ---------------------+
      |                                                                          |
      |   core state  --- io --->  memory environment (RAM, status, ports, src)  |
      |       ^                                     |                            |
      |       +------------------ rdata ------------+                            |
      +--------------------------------------------------------------------------+
                                  compared with
             intel4004-simulator (behavioural)   intel4004-gatelevel (gates)
```

The **profile** modelled is `single-chip-per-bank` (ING04 section 3.3), the Level 1 default. The
`published` profile (ING06) is out of scope for K1; section 4.4 says where it would plug in.

## 2. The core state (ING04 section 7)

| Field | Width | Reset | Meaning |
|---|---:|---:|---|
| `pc` | W | 0 | program counter, modulo 2^W |
| `acc` | 4 | 0 | accumulator |
| `cy` | 1 | 0 | carry; after a subtract, 1 means *no borrow* |
| `regs[0..16]` | 4 each | 0 | `R0..R15`; pair `Pp` is `(R2p, R2p+1)`, `R2p` the high nibble |
| `stack[0..3]` | W each | 0 | return-address slots, **oracle numbering** (section 7.3) |
| `sp` | 2 | 0 | next-write stack pointer; `Inv`: `sp != 3` |
| `halted` | 1 | 0 | set by `HLT`; only reset clears it |
| `dcl` | 3 | 0 | the `DCL` latch: `ACC[2:0]` at the last `DCL` (ING04 section 6) |

That is **25 fields**, and at `W = 12` it is 123 bits: ING04 section 7's 133 core flops less the
2 phase bits and 8 `IR` bits, which are microarchitecture and are not in the ISA state.

**Width.** `W` is a runtime parameter in `8..=12` (as in `ingot4-isa`). `W = 12` is the
architectural width, `W = 8` the window profile (ING04 section 9, P1). Any other value is refused
with a typed error.

**Profile parameter.** `hlt_enable` (ING04 section 4.4, Q3) is a model parameter, default `true`.
It is not state.

### 2.1 The inputs of one step

| Input | Width | Read by | Meaning |
|---|---:|---|---|
| `byte0` | 8 | every instruction | `ROM[pc]` |
| `byte1` | 8 | `JCN FIM JUN JMS ISZ` | `ROM[(pc+1) mod 2^W]` |
| `fin_byte` | 8 | `FIN` | the byte at the `FIN` address (section 6.3) |
| `rdata` | 4 | `SBM RDM RDR ADM RD0..RD3` | the `cbus4` read data |
| `test` | 1 | `JCN` | the **pin level** of `TEST`, sampled at the executing clock |
| `core_en` | 1 | every step | clock enable (ING04 section 6); tied high in Level 1 |

An input that an instruction does not read is a don't-care: the next state and `io` must not
depend on it. K1 tests this (section 12), and the miter leaves it free.

**`TEST` polarity (ING04 section 3.5).** The `JCN` bit-0 condition is true when `test = 0`.
`test = 1` means "not asserted", which is the value both oracles behave as. **This is the opposite
of `ingot4-isa`**, whose `TEST` is active high; do not copy that line across.

## 3. Outputs: `io`, lengths and tags

### 3.1 `io`, the `cbus4` request (ING04 section 5.2)

| Signal | Width | Value |
|---|---:|---|
| `exec` | 1 | 1 iff an instruction executes in this step (`core_en` and not `halted`) |
| `src_strobe` | 1 | 1 for `SRC` |
| `src` | 8 | for `SRC`: `R[2p]:R[2p+1]`; otherwise 0 |
| `cm_rom` | 1 | 1 for `WRR` and `RDR` |
| `cm_ram` | 4 | `decode(dcl)` for `SRC`, `WRM WMP WR0..WR3 SBM RDM ADM RD0..RD3`; otherwise 0 |
| `opa` | 4 | `byte0[3:0]` when `cm_rom` or `cm_ram != 0` and not `src_strobe`; otherwise 0 |
| `wdata` | 4 | `acc` (the value before the instruction) under the same condition as `opa`; otherwise 0 |

`decode(dcl)` in this profile is one-hot on `dcl[1:0]`: `00 -> 0001`, `01 -> 0010`,
`10 -> 0100`, `11 -> 1000`. It is one function in one place (ING04 F5), so the `published` mapping
can replace it without touching anything else.

`WPM` asserts neither command line: it is a one-byte no-op (F7).

**Qualified fields.** The model emits 0 in an unqualified data field. A netlist need not: the miter
compares `src` only under `src_strobe`, and `opa` and `wdata` only under the condition in the
table. `exec`, `src_strobe`, `cm_rom` and `cm_ram` are compared always.

**The master-side rule (ING04 section 5.2 rule 2).** No field of `io`, and no ROM address,
depends on `rdata`. In the model this is a property K1 checks, and it is why the system model can
compute `io` first, fetch `rdata`, and then compute the next state.

### 3.2 Lengths and clocks

| Case | `consumed` (ROM bytes the PC steps over) | `clocks` | `done_1` |
|---|---:|---:|---:|
| `core_en = 0`, or `halted` | 0 | 1 | 1 |
| one-byte instruction (and every undefined byte) | 1 | 1 | 1 |
| `JCN FIM JUN JMS ISZ` | 2 | 2 | 0 |
| `FIN` | 1 | **2** | 0 |

`done_1 = (clocks != 2)`. `FIN` is the one instruction whose clock count differs from its length:
its second clock reads a data byte, not an instruction byte (ING04 section 4.2).

**"Cycles" means netlist clocks of this design.** It is not the timing of the historical part.
ING04 Level 3 (cycle accuracy) is excluded, and there is no cycle table in the repository.

### 3.3 The tag: nothing undefined is silent

Every step carries a 3-bit `tag`. The model always returns a defined next state, and says which
kind of step it was.

| `tag` | Name | When | Effect |
|---:|---|---|---|
| 0 | `Executed` | a defined instruction ran | section 5 |
| 1 | `UndefinedAsNop` | `byte0` in `0x02..=0x0F`, `0xFE`, `0xFF` | `pc <- pc+1` only |
| 2 | `HltDisabled` | `byte0 = 0x01` with `hlt_enable = false` | `pc <- pc+1` only |
| 3 | `Halted` | `halted`, with `core_en = 1` | nothing |
| 4 | `Disabled` | `core_en = 0` | nothing |

`Disabled` wins over `Halted`, which wins over the byte-based tags. The tag is a report, not
architectural state, and the miter does not compare it. Shape errors (a wrong input or state
width, a bad `W`) are **refusals**: a typed `IsaError`, no state.

The lock-step adapter (`IsaOracle`, as in `ingot4-isa`) turns tags 1 and 2 into an `Err` naming
the byte and address after executing the step, so a run can never report "agree" across a byte
that no oracle voted on.

## 4. The memory environment (RAM and port state, C2)

The environment holds what lies outside the core. It is plain concrete Rust (it is not
bit-blasted: its 1,306 bits exceed what one claim can carry, and ING04 section 10 checks bricks
separately).

### 4.1 State

| Field | Shape | Reset | Oracle field | Notes |
|---|---|---:|---|---|
| `ram` | `[4 banks][4 regs][16] x 4 bits` | 0 | `ram` | main characters |
| `status` | `[4][4][4] x 4 bits` | 0 | `ram_status` | status characters |
| `outputs` | `[4] x 4 bits` | 0 | `ram_output` | one latch per bank, written by `WMP` |
| `rom_port` | 4 bits | 0 | `rom_port` | one latch for the whole system (F4) |
| `src` | 6 bits (`reg` 2, `char` 4) | 0 | `ram_register`, `ram_character` | `Broadcast` latch (F18) |

The sixth C2 item, `dcl`, is **core** state (section 2). The oracles keep it as a 2-bit
`ram_bank`.

Core (123 bits at `W = 12`) plus environment (1,306) is 1,429 bits: the gate-level oracle's 1,428
flops plus the third `dcl` bit.

### 4.2 Reading

Let `bank` be the selected line of `cm_ram` (the OR of all selected banks, ING04 rule 1; only one
can be set in this profile), and `(r, c)` the latched `src`.

| When | `rdata` |
|---|---|
| `cm_ram != 0` and `opa` in `8, 9, B` (`SBM RDM ADM`) | `ram[bank][r][c]` |
| `cm_ram != 0` and `opa` in `C..F` (`RD0..RD3`) | `status[bank][r][opa - C]` |
| `cm_rom` and `opa = A` (`RDR`) | `rom_port` (**loop-back**, the oracle behaviour) |
| anything else | 0 |

### 4.3 Writing (at the end of the executing step)

| When | Write |
|---|---|
| `src_strobe` | `src <- io.src[5:0]` (bits 7:6 are dropped, F2; `Broadcast`: whatever `cm_ram` says, F18) |
| `cm_ram != 0`, `opa = 0` (`WRM`) | `ram[bank][r][c] <- wdata` |
| `cm_ram != 0`, `opa = 1` (`WMP`) | `outputs[bank] <- wdata` |
| `cm_ram != 0`, `opa` in `4..7` (`WR0..WR3`) | `status[bank][r][opa - 4] <- wdata` |
| `cm_rom`, `opa = 2` (`WRR`) | `rom_port <- wdata` |

The `src` latch keeps the address whatever `dcl` does later: `SRC; DCL; WRM` writes, in the newly
selected bank, the address given to `SRC`.

### 4.4 A worked example

```text
  start: everything 0
  FIM P0, 0x25   2 0 2 5    R0 = 2, R1 = 5
  LDM 2          D 2        acc = 2
  DCL            F D        dcl = 010            (bank 2)
  SRC P0         2 1        io: src_strobe, src = 0x25, cm_ram = 0100
                            env.src = (reg 2, char 5)
  LDM 9          D 9        acc = 9
  WRM            E 0        io: cm_ram = 0100, opa = 0, wdata = 9
                            env.ram[2][2][5] = 9
  CLB            F 0        acc = 0, cy = 0
  RDM            E 9        io: cm_ram = 0100, opa = 9;  env answers rdata = 9
                            acc = 9
```

**The `published` profile** would change `decode(dcl)`, the latch rule (`Selected`), chip select
on `src[7:6]`, and replace the loop-back `rom_port` with input pins. None of that is in K1, and
no rule in section 5 would change.

## 5. The 46 instructions

### 5.1 Notation

`hi = byte0[7:4]`, `lo = byte0[3:0]`; `r = lo` (a register number); `p = lo[3:1]` (a pair
number, pair `Pp` = `R[2p]:R[2p+1]`); `n = lo` (an immediate); `b1 = byte1`;
`pc1 = pc+1`, `pc2 = pc+2`, modulo 2^W; `page(a)` is `a[W-1:8]` (empty at `W = 8`);
`{a, b}` is bit concatenation. All right-hand sides use the state **before** the instruction.
Anything a row does not mention is unchanged. The `cy` column is the whole flag behaviour: the
machine has no other flag. "Clk" is netlist clocks.

### 5.2 Register, jump and call instructions (0x00 to 0xDF)

| # | Instr | Encoding | Clk | State update | `cy` |
|---:|---|---|---:|---|---|
| 1 | `NOP` | `00` | 1 | `pc <- pc1` | unchanged |
| - | `HLT` | `01` | 1 | `halted <- 1`, `pc <- pc1` (repository convention, not one of the 46; F9) | unchanged |
| 2 | `JCN c,a` | `1c aa` | 2 | `pc <- taken ? {page(pc2), b1} : pc2` (section 6.1) | unchanged |
| 3 | `FIM Pp,d` | `2(2p) dd` | 2 | `R[2p] <- b1[7:4]`, `R[2p+1] <- b1[3:0]`, `pc <- pc2` | unchanged |
| 4 | `SRC Pp` | `2(2p+1)` | 1 | `pc <- pc1`; `io.src_strobe`, `io.src = {R[2p], R[2p+1]}` | unchanged |
| 5 | `FIN Pp` | `3(2p)` | 2 | `R[2p] <- fin_byte[7:4]`, `R[2p+1] <- fin_byte[3:0]`, `pc <- pc1` | unchanged |
| 6 | `JIN Pp` | `3(2p+1)` | 1 | `pc <- {page(pc1), R[2p], R[2p+1]}` | unchanged |
| 7 | `JUN a` | `4h ll` | 2 | `pc <- {lo, b1}[W-1:0]` | unchanged |
| 8 | `JMS a` | `5h ll` | 2 | push `pc2`; `pc <- {lo, b1}[W-1:0]` | unchanged |
| 9 | `INC Rr` | `6r` | 1 | `R[r] <- R[r]+1 mod 16`, `pc <- pc1` | **unchanged** |
| 10 | `ISZ Rr,a` | `7r aa` | 2 | `R[r] <- R[r]+1 mod 16`; `pc <- (R[r]+1 mod 16 != 0) ? {page(pc2), b1} : pc2` | **unchanged** |
| 11 | `ADD Rr` | `8r` | 1 | `{cy, acc} <- acc + R[r] + cy`, `pc <- pc1` | carry out |
| 12 | `SUB Rr` | `9r` | 1 | `{cy, acc} <- acc + ~R[r] + ~cy`, `pc <- pc1` | 1 = no borrow |
| 13 | `LD Rr` | `Ar` | 1 | `acc <- R[r]`, `pc <- pc1` | unchanged |
| 14 | `XCH Rr` | `Br` | 1 | `acc <- R[r]`, `R[r] <- acc` (swap), `pc <- pc1` | unchanged |
| 15 | `BBL n` | `Cn` | 1 | `acc <- n`, `pc <- pop` | unchanged |
| 16 | `LDM n` | `Dn` | 1 | `acc <- n`, `pc <- pc1` | unchanged |

### 5.3 Memory and port instructions (0xE_)

Each is one byte and one clock, with `pc <- pc1`. `M` is the RAM main character, `S[k]` status
character `k`, both addressed by the environment (section 4); the core sees only `rdata`.

| # | Instr | Byte | Core update | `io` | Environment effect | `cy` |
|---:|---|---|---|---|---|---|
| 17 | `WRM` | `E0` | none | `cm_ram`, `wdata = acc` | `M <- acc` | unchanged |
| 18 | `WMP` | `E1` | none | `cm_ram`, `wdata = acc` | `outputs[bank] <- acc` | unchanged |
| 19 | `WRR` | `E2` | none | `cm_rom`, `wdata = acc` | `rom_port <- acc` | unchanged |
| 20 | `WPM` | `E3` | none | no command line | none (F7) | unchanged |
| 21 | `WR0` | `E4` | none | `cm_ram`, `wdata = acc` | `S[0] <- acc` | unchanged |
| 22 | `WR1` | `E5` | none | `cm_ram`, `wdata = acc` | `S[1] <- acc` | unchanged |
| 23 | `WR2` | `E6` | none | `cm_ram`, `wdata = acc` | `S[2] <- acc` | unchanged |
| 24 | `WR3` | `E7` | none | `cm_ram`, `wdata = acc` | `S[3] <- acc` | unchanged |
| 25 | `SBM` | `E8` | `{cy, acc} <- acc + ~rdata + ~cy` | `cm_ram` | answers `M` | 1 = no borrow |
| 26 | `RDM` | `E9` | `acc <- rdata` | `cm_ram` | answers `M` | unchanged |
| 27 | `RDR` | `EA` | `acc <- rdata` | `cm_rom` | answers `rom_port` | unchanged |
| 28 | `ADM` | `EB` | `{cy, acc} <- acc + rdata + cy` | `cm_ram` | answers `M` | carry out |
| 29 | `RD0` | `EC` | `acc <- rdata` | `cm_ram` | answers `S[0]` | unchanged |
| 30 | `RD1` | `ED` | `acc <- rdata` | `cm_ram` | answers `S[1]` | unchanged |
| 31 | `RD2` | `EE` | `acc <- rdata` | `cm_ram` | answers `S[2]` | unchanged |
| 32 | `RD3` | `EF` | `acc <- rdata` | `cm_ram` | answers `S[3]` | unchanged |

`opa` is the low nibble of the byte on every row except `WPM`.

### 5.4 Accumulator instructions (0xF0 to 0xFD)

Each is one byte and one clock, with `pc <- pc1`.

| # | Instr | Byte | `acc` | `cy` |
|---:|---|---|---|---|
| 33 | `CLB` | `F0` | `0` | `0` |
| 34 | `CLC` | `F1` | unchanged | `0` |
| 35 | `IAC` | `F2` | `acc+1 mod 16` | `acc == 15` |
| 36 | `CMC` | `F3` | unchanged | `NOT cy` |
| 37 | `CMA` | `F4` | `~acc` | unchanged |
| 38 | `RAL` | `F5` | `{acc[2:0], cy}` | `acc[3]` |
| 39 | `RAR` | `F6` | `{cy, acc[3:1]}` | `acc[0]` |
| 40 | `TCC` | `F7` | `cy` (0 or 1) | `0` |
| 41 | `DAC` | `F8` | `acc+15 mod 16` | `acc != 0` (1 = no borrow) |
| 42 | `TCS` | `F9` | `cy ? 10 : 9` | `0` |
| 43 | `STC` | `FA` | unchanged | `1` |
| 44 | `DAA` | `FB` | if `acc > 9` or `cy`: `acc+6 mod 16`, else unchanged | `cy OR (adjusted AND acc+6 > 15)` |
| 45 | `KBP` | `FC` | `0->0, 1->1, 2->2, 4->3, 8->4`, every other value `->15` | unchanged |
| 46 | `DCL` | `FD` | unchanged; **`dcl <- acc[2:0]`** | unchanged |

### 5.5 Examples

| Before | Byte | After | Why |
|---|---|---|---|
| `acc=9, R3=8, cy=1` | `83` | `acc=2, cy=1` | `9+8+1 = 18 = 1 0010` |
| `acc=3, R1=5, cy=0` | `91` | `acc=14, cy=0` | `3 + 10 + 1 = 14`; `cy=0` on entry is a carry-in of 1; no carry out means borrow |
| `acc=12, cy=0` | `FB` | `acc=2, cy=1` | `12 > 9`, `12+6 = 18` overflows |
| `acc=5, cy=1` | `FB` | `acc=11, cy=1` | adjusted because `cy`; no overflow, `cy` stays 1 |
| `acc=0, cy=1` | `F8` | `acc=15, cy=0` | borrow |
| `acc=6` | `FC` | `acc=15` | two keys down is the error code |
| `R4=15` | `74 10` | `R4=0`, fall through | `ISZ` result zero |

## 6. Page rules and `FIN`

Every "same page" instruction takes the page of the **address after the instruction**. A page is
256 bytes. At `W = 8` there is one page and the page field is empty.

```text
   address   instruction            page used
   0x0FD     JCN (2 bytes)          page(0x0FF) = 0x0      in-page control
   0x0FE     JCN / ISZ (2 bytes)    page(0x100) = 0x1      straddles: next page
   0x0FF     JCN / ISZ (2 bytes)    page(0x101) = 0x1
   0x0FE     JIN / FIN (1 byte)     page(0x0FF) = 0x0
   0x0FF     JIN / FIN (1 byte)     page(0x100) = 0x1      ING04 F1, X1: the next page
```

`PC` wraps modulo 2^W, so an instruction ending at `2^W - 1` takes page 0.

### 6.1 `JCN` conditions

```text
   c3 = invert      c2 = acc == 0      c1 = cy      c0 = (test == 0)
   taken = c3 XOR ((c2 AND acc==0) OR (c1 AND cy) OR (c0 AND NOT test))
```

`c = 0` never jumps and `c = 8` always jumps. With `test = 1` (not asserted), `c = 1` never jumps
and `c = 9` always jumps, which is what both oracles do.

### 6.2 `ISZ` writes even when it does not jump

The register is incremented in both cases. The branch condition is on the **new** value.

### 6.3 `FIN` in two clocks

```text
   clock 1:  rom_addr = pc                      (byte0 = 0x3(2p); PC advances)
   clock 2:  rom_addr = {page(pc+1), R0, R1}    (fin_byte; written to Pp; PC holds)
```

The address uses `R0:R1` from **before** the instruction, so `FIN P0`, which overwrites its own
pointer, is well defined. The model exports the addresses so the miter can compare them:

```text
   fetch_addresses(state, byte0, core_en) -> (obs_1, obs_2)
       obs_1 = pc
       obs_2 = halted or not core_en  ->  pc
               byte0 is FIN           ->  {page(pc+1), R0, R1}
               otherwise              ->  (pc+1) mod 2^W      (meaningful only if clocks = 2)
```

Unlike `ingot4-isa`, `obs_2` depends on `byte0`. It never depends on `rdata`.

## 7. Undefined bytes, halting, the stack, reset

### 7.1 Classification of all 256 first bytes

| Bytes | Count | Class |
|---|---:|---|
| `00`, `10..FD` | 239 | the 46 instructions |
| `01` | 1 | `HLT` (or `HltDisabled`) |
| `02..0F`, `FE`, `FF` | 16 | undefined: one-byte `NOP`, tag `UndefinedAsNop` |

Both oracles **reject** the 16 undefined bytes with `UnknownOpcode`. Executing them as `NOP` is a
design default (ING04 section 4.4; X6 unresolved), judged only by this model and the netlist
check, never by oracle vote.

### 7.2 Halted and disabled

With `core_en = 0` or `halted`, the step is the identity: every state field holds, `consumed = 0`,
`clocks = 1`, `exec = 0`, all command lines and strobes 0. `HLT` itself leaves `pc` at its own
address plus one, as both oracles do.

### 7.3 The stack

Three slots and a next-write pointer, the oracles' numbering:

```text
   push v :  stack[sp] <- v ;  sp <- (sp + 1) mod 3
   pop    :  sp <- (sp - 1) mod 3 ;  result <- stack[sp]
```

There is no overflow or underflow detection. A fourth nested `JMS` overwrites the oldest return
address; a `BBL` on an empty stack pops whatever the slot holds (F17, tagged
`oracle-vs-published` in the corpus).

`sp = 3` is unreachable from reset (`Inv`). The model is still total, restating `ingot4-isa`'s
"as built" rule: a push at `sp = 3` writes slot 2 and sets `sp <- 0`; a pop at `sp = 3` reads slot
1 and sets `sp <- 2`. Both oracles reject `sp >= 3`, so only a unit test covers this.

### 7.4 Reset

Every core field (section 2) and every environment field (section 4.1) becomes 0: `pc`, `acc`,
`cy`, all registers, all stack slots, `sp`, `halted`, `dcl`, main and status RAM, the four output
latches, the ROM port and the `src` latch. The program ROM is not touched by reset. In the netlist
the reset is asynchronous on every flop (ING04 section 6); phase and `IR` reset with it but are
not ISA state.

`State::reset(w)` and `Env::reset()` are functions; reset is not an input of `step`.

## 8. The abstraction function (for the refinement, slice P3)

The refinement is stuttering with `K = 2`: one `step` corresponds to one or two netlist clocks
(ING04 section 10.2). The core is checked with its slaves **cut**.

| Ingredient | Ingot-4X |
|---|---|
| `step_A` | `ingot4x-isa::Isa::step` (core only) |
| `Boundary(s)` | `phase = 0` (includes halted states) |
| `Inv(s)` | `sp != 3`, `phase != 3`, plus what P2 finds the proof needs |
| `abs(s)` | the table below |
| `ext(i_1, i_2)` | `byte0` = ROM byte of clock 1; `byte1` or `fin_byte` = ROM byte of clock 2; `rdata`, `test`, `core_en` as sampled at the executing clock |
| `done_k` | `done_1 = (clocks != 2)`, computed on the specification side |
| `obs_k` | `rom_addr` on every clock; the `cbus4` outputs on every clock (all 0 except on the executing clock), data fields compared only when qualified (section 3.1) |

| Model field | Netlist state |
|---|---|
| `pc`, `acc`, `cy`, `halted`, `dcl` | the same flops (identity) |
| `regs[r]` | register file word `r` |
| `stack[k]` | kit stack slot `(k + 1) mod 3` (PF46d section 10.1: the netlist pointer names the top entry) |
| `sp` | the stack pointer value (same in both numberings) |
| not mapped | `phase`, `IR`: free at a boundary |

The stack rotation assumes the kit `stack` is reused unchanged (ING04 section 6). If the extraction
slice changes its numbering, this table changes with it, not the model.

`core_en`: ING04 makes it part of the claim. This model gives the boundary case (`core_en = 0` is
a stutter). How a `core_en` that drops **between** the two clocks of an instruction is covered is
open (section 13, Q6).

**The system view.** For slice P4, `system_step = step + Env` is the specification composed with
the brick models. In the oracle-compatible system the netlist's RAM bricks each hold a `src`
latch; with `Broadcast` all four are equal, and `abs` maps any one of them to `env.src` under that
invariant.

**The gap.** The model is Rust, not a Warrant machine. VER18 section 9.2 proposes
`gate.isa-model.rust-not-warrant` and `gate.isa-model.matches-oracles`; this document adds no id
and does not edit the catalogue.

## 9. Oracle differential plan

The oracles are `intel4004-simulator` and `intel4004-gatelevel`. The machine compared with them is
the **system model** (core plus environment), one instruction at a time.

### 9.1 What is compared

Core: `pc`, `acc`, `cy`, `regs`, `stack`, `sp`, `halted`, and `dcl[1:0]` against `ram_bank`.
Environment: `ram`, `status`, `outputs`, `rom_port`, `src` against `ram_register` and
`ram_character`.

The `cpu-lockstep` tuple today has **no** RAM, status, port, bank or `SRC` fields (F16). Slice C2
(issue #21557) adds them, and K1 depends on it: a comparison without them would pass with a broken
RAM. K1 uses C2's extended tuple for lock-step. The fuzz (section 10) additionally compares the
**full** RAM arrays from the two snapshots, not only a digest.

### 9.2 Where the oracles lack state or behaviour

| Item | Behavioural oracle | Gate-level oracle | Judged by |
|---|---|---|---|
| RAM, status, outputs, ROM port, `src`, bank | has all | has all | both, after C2 |
| `dcl[2]` | no (2-bit `ram_bank`) | no | unit test; later the netlist miter |
| `src[7:6]` | dropped | dropped | unit test (the `io.src` value) |
| `cbus4` outputs (`io`) | no | no | unit tests of section 3.1; later the miter |
| `TEST` asserted (`test = 0`) | pin never asserted | pin never asserted | unit truth table |
| `core_en = 0` | no | no | unit test |
| undefined bytes | `UnknownOpcode`, state unchanged | the same | unit test; oracles checked only for refusal |
| halted | refuses to step | the same | unit test |
| `hlt_enable = false` | no such option | no such option | unit test |
| `RDR` from input pins | loop-back only | loop-back only | not in this profile |
| `PC` past `0xFFF` | **refuses** the fetch or target | wraps, but refuses a two-byte instruction at `0xFFF` | gate-level where it executes; else unit test |
| `W < 12` | no | no | unit test; later the netlist |
| `sp = 3` | rejected | rejected | unit test |
| stack depth 4 (F17), `DCL` codes (F5), `SRC` chip select (F2), `SRC` latching (F18) | oracle behaviour | oracle behaviour | both agree; tagged `oracle-vs-published` |
| `FIN`/`JIN` at a page end (F1) | next page | next page (corrected by #21593) | both |

Where an oracle refuses a case, it **does not vote**. That is recorded and counted, and is never
reported as agreement. Where the two oracles disagree with each other, ING04 section 10.5 applies:
stop, print both traces, record a finding; do not adjust the model to make the run pass.

### 9.3 Directed coverage over all defined bytes

For each of the 240 bytes `00`, `01`, `10..FD`, K1 runs the system model and both oracles from
seeded states: exhaustive over the instruction's footprint where that is small (for example
`ADD Rr`: every `acc x R[r] x cy`, for every `r`; `DAA`, `KBP` and the other accumulator
instructions: every `acc x cy`), with the rest of the state sampled from a fixed seed. Page-end
addresses of section 6 are directed cases, not left to chance.

## 10. Fuzz plan (ING04 section 10.3.1)

A state-randomised differential fuzz over **three** machines: behavioural oracle, gate-level
oracle, and the system model. A 256-first-byte sweep from reset missed F1; this is what found it.

**One case** is `(ROM[4096], core state, environment state, step limit)`.

| Part | How it is generated |
|---|---|
| ROM | random bytes, with `0x01` and the undefined bytes down-weighted so runs do not end early |
| `pc` | forced to `xFD`, `xFE`, `xFF` and `x00` of random pages in most cases; uniform in the rest; `0xFFE`, `0xFFF` included and classified as in 9.2 |
| registers, `acc`, `cy` | uniform |
| stack, `sp` | uniform, `sp < 3` |
| RAM, status, outputs, ROM port, `src`, bank | uniform, every nibble |
| `test`, `core_en` | 1 and 1: the only values the oracles can vote on |
| step limit | one constant, identical for all three (PF46 section 10.1) |

**Seeding the oracles.** `intel4004-simulator` state fields are public and are assigned directly;
`intel4004-gatelevel` takes a `GateState` through `restore`. No oracle crate is edited.

**A run ends** at the step limit, at `HLT`, at an undefined byte (both oracles must return
`UnknownOpcode` with state unchanged, and the model must show only `pc+1` and tag 1), or when an
oracle does not vote (the `0xFFF` cases). After every step the three states of 9.1 are compared.

**Determinism and size.** A fixed seed in CI, printed on failure with the case number so one case
can be replayed. The CI run is at least 512 cases of up to 256 steps in the release profile; a
longer campaign is selected by an environment variable. These numbers are floors chosen here, not
requirements of ING04; raise them if the run time allows.

**Vacuity guards.** The harness **fails** if any of these counters is zero at the end: each of the
240 defined bytes executed and voted on by both oracles; each page-end offset reached by each of
`JCN ISZ JIN FIN`; a `BBL` on a wrapped stack; a RAM read-back of a non-zero nibble in each bank;
the number of admitted (not refused) cases.

**Sensitivity controls.** With each of these defects planted in the model, the same fuzz must
report a divergence: page taken from the instruction's own address (F1 reintroduced); `INC`
changes `cy`; aliased RAM banks; status written to main; `WMP` ignores the bank; `src` latched
only when selected (needs a `SRC; DCL; WRM` path); `DAA` clears `cy`; a two-slot stack.

**About F1 and F17.** ING04 asks the fuzz to re-find them. F1 has since been corrected in the
gate-level oracle (#21593), so it can now be shown only by the planted-defect control above. F17
is a difference from published silicon on which the oracles agree, so a differential fuzz cannot
report it; it is pinned by a directed test.

**Outside the fuzz.** `test = 0`, `core_en = 0`, `RDR` from pins and the undefined bytes cannot be
voted on by the oracles. They are judged by the model's unit checks only.

## 11. The crate (what K1 builds)

`code/packages/rust/ingot4x-isa`, mirroring `ingot4-isa`:

| Module | Content |
|---|---|
| `state.rs` | `State<V>` (25 fields), widths, names, `reset`, shape checks |
| `step.rs` | `Isa { w, hlt_enable }`, `step`, `step_with(defect)`, `fetch_addresses`, `Step<V>`, `Io<V>`, `Tag` |
| `env.rs` | the memory environment of section 4 and `system_step` |
| `opcodes.rs` | decode and mnemonics for all 256 bytes |
| `concrete.rs`, `symbolic.rs` | 64-lane evaluation; AIG of one core step |
| `defect.rs`, `oracle.rs`, `error.rs` | broken-rule mutants; `IsaOracle` for `cpu-lockstep`; typed refusals |
| `capabilities.rs` | no capabilities (pure), with effect certificate |

```rust
pub struct Step<V> {
    pub next: State<V>,
    pub io: Io<V>,      // exec, src_strobe, src, cm_rom, cm_ram, opa, wdata
    pub consumed: V,    // 2 bits: 0, 1 or 2
    pub clocks: V,      // 2 bits: 1 or 2
    pub done_1: V,      // 1 bit
    pub tag: V,         // 3 bits, section 3.3
}

pub fn step<D: BvDomain>(
    &self, d: &mut D, s: &State<D::V>,
    byte0: &D::V, byte1: &D::V, fin_byte: &D::V,
    rdata: &D::V, test: &D::V, core_en: &D::V,
) -> Result<Step<D::V>, IsaError>;
```

The crate depends on the kit (`hw-proof`, `bit-blaster`, `cpu-lockstep`), not on
`ingot4-netlist` (ING04 section 5.5) and not on `ingot4-isa`.

## 12. Acceptance criteria for K1 (issue #21601)

1. **Specs first, C2 first.** This document is reviewed; C2 (#21557) is merged.
2. **All 46 instructions** plus `HLT` implemented once over `BvDomain`; all 256 first bytes
   classified as in 7.1; no byte panics; every undefined byte changes only `pc` and carries its tag.
3. **Concrete and symbolic.** The AIG is built at `W = 8` and `W = 12`, its AND count is reported,
   and it agrees with `Concrete` on simulation over random inputs, `io` and `tag` included.
4. **Both oracles, all defined bytes** (9.3), including the recorded final states of the existing
   golden programs G1-G7, G5e and U1 through the lock-step adapters.
5. **State-randomised fuzz** of section 10 is clean except for tagged findings, with every vacuity
   counter non-zero and every sensitivity control caught.
6. **Model-only rules unit-tested:** `test = 0` truth table; `core_en = 0` and halted identity;
   `hlt_enable = false`; undefined bytes; `sp = 3`; `W = 8` page, wrap and truncation; `dcl[2]`;
   the `io` table of 3.1 for every byte; `clocks` and `fetch_addresses`.
7. **Independence properties:** `io` and `fetch_addresses` do not depend on `rdata`; no output
   depends on an input the instruction does not read (2.1).
8. **Mutants:** every `Defect` is killed, by lock-step where the oracles can see it and by a
   directed test where they cannot.
9. **Repository standards:** BUILD, BUILD_windows, README, CHANGELOG, effect certificate, literate
   source, line coverage at least 95 %. No edit to either oracle crate or to Ingot-4.

**Status words (VER31).** What K1 establishes is **`tested`**: agreement with the oracles by
lock-step and fuzz. It establishes nothing about a netlist. The later refinement (P3) targets
**`checked`**: certificates from our own solver, checked by our own `drat-check`. No result here
or there is called "proved".

## 13. Open questions

Each has the reading this document uses until it is answered. None changes ING04 by itself.

| # | Question | Reading used here |
|---|---|---|
| **Q1** | ING04 3.1, 3.2 (F1), 3.5 and 10.3 describe the `FIN`/`JIN` page disagreement as open, with programs tagged "until O3". The gate-level oracle was corrected on `origin/main` (#21593). ING04 needs a status update, and 10.3.1's "re-finds F1" cannot happen on a healthy tree | both oracles give the next page; F1 is covered by a planted defect |
| **Q2** | ING04 10.3.1 and #21601 say the common-mode case is "`TEST = 1` (asserted)". ING04 3.5 says asserted is **0** and the adapters tie the pin to 1 | 3.5 (the definition) is followed: oracles vote on `test = 1`, `test = 0` is model-only |
| **Q3** | Is `cm_ram` asserted during `SRC`? ING04 5.2's table says "asserted for RAM instructions"; rule 3 needs it for a `Selected` slave. Should `cm_rom` also be asserted during `SRC`, so a `Selected` ROM-port chip can latch? | `cm_ram` yes, `cm_rom` no. It does not affect oracle comparison (`Broadcast`). Must be settled before K2 freezes the netlist |
| **Q4** | ING04 does not define `opa`, `wdata` and `src` on steps that do not use them, or whether `exec` is 1 for non-I/O instructions | unqualified fields are don't-care (model emits 0); `exec` is 1 on the executing clock of every instruction |
| **Q5** | ING04 5.5 puts reference models in `brick-models` (ING05) and "does not place models"; it has no RAM or port model today. Is K1's environment (section 4) an allowed second, lock-step-only model, or should K1 wait for `ram-model`/`port-model`? Slice C4 also names a port-environment adapter | K1 carries its own small environment; it is not a brick reference model and is not cited by a brick claim. C4 may reuse it |
| **Q6** | `core_en = 0` between clock 1 and clock 2 of a two-clock instruction: the netlist holds `phase = 1`, which is not a boundary | the model is per instruction. P3 assumes `core_en` steady over an instruction and covers wait states with a separate stutter claim (the ING07 6.5 approach for `READY`) |
| **Q7** | C2 is described as adding `dcl`; the oracles expose only the 2-bit bank | C2 compares the bank, `dcl[1:0]`; `dcl[2]` is model and netlist only |
| **Q8** | ING04 10.3 excludes programs at `0xFFF` (F8), while 10.3.1 forces `pc` to "the other page ends", which includes it | the fuzz includes them and classifies an oracle refusal as "does not vote" |
| **Q9** | ING04's X items (X2, X3, X5 to X8) are unconfirmed against primary documentation; X6 (undefined bytes) is a default | ING04's recorded defaults |
