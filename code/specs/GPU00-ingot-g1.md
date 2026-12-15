# GPU00 - Ingot-G1: the smallest honest GPU, a beam-racing shader array built from our own gates

**Status:** Draft, **specification only**. No implementation code exists for
Ingot-G1; every cell count, flip-flop count and area figure below is an
*estimate* made from the measured sizes of the Ingot-4 blocks, and every
"proof" row is a *plan*. Nothing here is claimed `exhaustive`, `checked` or
`tested` yet; section 7 says which rung each plan can reach and only that.
**Issue:** #21023 (milestone M5 of epic #20816). Package follow-up: #21022
shape (Tiny Tapeout), see section 5.
**Parents:** [ING00](ING00-ingot-cpu-family.md) section 2.1 (the GPU branch),
[ING01](ING01-ingot-scaling-roadmap.md) sections 2.3, 4 and 4.5 (bricks).
**Reuses:** [PF46](PF46-ingot-4-cpu.md) and [PF46d](PF46d-ingot-4-top-level.md)
(the external-ROM contract, the reset convention, the pin-map style),
[VER18](VER18-hardware-proofs.md) (proof methods and rungs),
[VER04w](VER04w-warrant-bits.md) (Warrant `Bits<N>` and the `machine` forward
plan).
**Naming note:** `G01`..`G09` in `code/specs/` are the *software* GPU
simulators (`G00-accelerator-architecture` and friends). This file is the
*hardware* GPU branch of the Ingot family, so it carries the `GPU` prefix to
stay out of their way. Inside this file "Ingot-G1" is the chip; "gate G1" is
ING00 section 9.1's 95%-coverage quality gate. They are unrelated.

---

## 0. The one-paragraph version

A GPU is a machine that runs **one instruction stream on many data lanes at
once**. Ingot-G1 is the smallest such machine we can honestly build: **four
lanes**, each with four 8-bit registers, all fed the *same* instruction byte
every clock. A lane cannot branch (there is only one program counter, and it is
shared); instead each lane has a one-bit **mask**, and an instruction that
would be unwanted in a lane is simply *not written* there (this is called
**predication**). There is no frame buffer and no RAM. Instead of storing a
picture we **race the beam**: the VGA timing generator says which pixel the
monitor is drawing right now, the four lanes compute the colours of the next
four pixels from `(x, y, frame)`, and the colours are shifted out of the chip
pins just in time. A shader is at most **16 one-byte instructions**, read from
an external 16-byte ROM, and 16 is not arbitrary: it is exactly the number of
clocks in which the beam crosses the four-by-four screen pixels that the four
lanes are responsible for (section 4). The chip is built *only* from the kit
that already exists (`hnl-builder`, `hardware-vm::hnl`, `hnl-aig`, `hw-proof`,
`hnl-verilog`, `vcd-writer`) plus two small new bricks, a **mask unit** and a
**vga-timing** generator.

```text
   external ROM (16 bytes)              Ingot-G1 (tt_um_ingot_g1)                 VGA monitor
   +------------------+   rom_data    +----------------------------------+
   | shader byte[0]   |-------------->| decode (shared) ---+             |  uo_out[7:0]
   | ...              |<--- rom_addr--| h[3:0] = shader PC |             |  hsync vsync
   | shader byte[15]  |   (4 bits)    |        +-----------v-----------+ |  R1 R0 G1 G0 B1 B0
   +------------------+               |  lane0 | lane1 | lane2 | lane3 | |------------------->
                                      |  4 x 8b regs, mask, colour       |   (6-bit colour,
                                      +-----------+----------------------+    2 bits/channel)
                                      vga-timing: h (0..799), v (0..524), frame
```

---

## 1. Why this is the smallest *honest* GPU, and what is left out

### 1.1 What makes it a GPU at all

Three ideas separate a GPU from a CPU, and each one is a block we must build
and a thing we must prove:

1. **SIMD lanes.** Many copies of a small datapath. Our four lanes are four
   instances of one module (`ig1_lane`); a lane is a register file, an ALU, a
   mask bit and a colour register.
2. **One instruction stream.** Fetch, decode and the program counter exist
   *once*, shared. This is the saving: the control logic (the expensive,
   irregular part of a CPU) is paid for once and amortised over the lanes.
3. **Predication instead of branching.** Because all lanes follow the same
   program, a lane cannot "go a different way". To handle `if (x < 80) red else
   blue`, every lane executes *both* arms and a per-lane mask decides which
   lane's registers actually change. A branch becomes a data-dependent *write
   enable*. That is the whole trick behind GPU "divergence", and the mask unit
   is the part of the design that is new to our kit.

The fourth idea, **beam racing**, is not about GPUs in general. It is how we
avoid memory: a 640x480 frame at 6 bits per pixel is 230,400 bits, orders of
magnitude beyond a Tiny Tapeout tile (Ingot-4 itself has 113 flops). So we
never store a pixel. A pixel's colour is a *function* of where the beam is,
computed in the few clocks before the beam needs it, exactly as the first
home consoles did.

### 1.2 What is deliberately left out

| Left out | Why it is safe to leave out |
|---|---|
| Frame buffer, any RAM | The whole point of beam racing; costs thousands of cells |
| Textures, sampling | Need RAM and a multiplier or filter |
| Multiplier, divider | Costly (SAT is weak on multipliers, ING01 section 4.3); shifts and adds cover the golden shaders. `ADD`, `SHL` and `SHR` build constants and ramps |
| Branches, loops, calls, stack | One shared PC; the shader is straight-line, so the PC is just a 4-bit counter (section 3.3) |
| Divergence stack (nested `if`/`else`) | A one-bit mask has depth one (section 2.4). Nested conditions are written as one combined compare. The limit is *defined*, not undefined |
| Per-lane memory, lane-to-lane communication | Lane **non-interference** is a proof obligation (section 7); a lane that could read another lane would make it false |
| Interrupts, I/O instructions | None needed; the only I/O is the VGA pins and the ROM |

### 1.3 Smaller alternatives, evaluated

The brief asks whether something *smaller* than 4 lanes x 8 bits is the right
first GPU. Four candidates were sized with the method of section 6 (cells from
the analogous Ingot-4 blocks; all are estimates):

| | **G1** (recommended) | **G1-2L** (fallback) | **G0** (4-bit lanes, Ingot-4 blocks) | G0-2L |
|---|---|---|---|---|
| Lanes x width | 4 x 8 | 2 x 8 | 4 x 4 | 2 x 4 |
| Horizontal replication R | 4 | 8 | 4 | 8 |
| Shader budget (instructions = clocks per group) | 16 | 16 | 16 | 16 |
| Image the shader sees | 160 x 240 (4 x 2 screen px each) | 80 x 240 (8 x 2) | 160 x 240 but **coordinates are 4 bits: patterns repeat every 16 shader px** | 80 x 240, same wrap |
| Colour | 6-bit (2 bits per channel) | 6-bit | 4-bit RGBI-style, 16 colours | 16 colours |
| Lane datapath | new 8-bit ALU (and/or/xor/add/sub/shift) | same | **`ingot4_alu` verbatim** (109 cells): add, sub, shifts-through-carry, **no and/or/xor** | same |
| Cells per lane (est.) | ~350 | ~350 | ~220 | ~220 |
| Cells, whole chip (est.) | **~1,740** (1,900 with Ingot-4-style glue) | ~1,020 (1,120 with glue) | ~1,240 (1,360 with glue) | ~790 (870 with glue) |
| Flip-flops (est.) | ~217 | ~127 | ~157 | ~97 |
| Golden shaders expressible (section 8: 6 shaders) | 6 of 6 | 6 of 6 (coarser) | 3 of 6 (no checkerboard, XOR pattern or `x < 81` compare) | 3 of 6 |
| Proof reuse | ALU, regfile, decoder re-proved at new widths (cheap: ALU is 2^20 inputs, exhaustive) | same | **receipts for `ingot4_alu` and `acc_cy` cited at their exact parameters** | same |

How to read the table:

* **The fixed cost dominates.** About 330 cells (the VGA counters and sync
  decode, the shared decoder, the colour mux and output registers, the frame
  counter) are paid whatever the lane count, so halving the lanes saves about
  *39%* of G1's cells, not 50%, and quartering the lane width saves about 29%.
* **G0's proof reuse is real but small.** G0 can cite the existing
  `ingot4-proofs` receipts for `ingot4_alu` (`gate/ingot4/alu/miter` and
  `.../exhaustive`) and the accumulator block at *exactly* the parameters they
  were proved at (ING01 section 4.3: a brick claim at width W is not a claim at
  2W). But the saving is a few seconds of proof time per block; the 8-bit ALU is
  2^20 inputs, comfortably inside the `enum_bits` limit of `hw-proof` (2^30
  patterns), so G1 proves its own ALU exhaustively too.
* **G0 fails the teaching goal.** The Ingot-4 ALU has no `AND`, `OR` or `XOR`
  (PF46 section 6.4: ops HOLD, PASS_B, ADD, SUB, IAC, CMA, CLC, CMC, TCC, CLB,
  RAL, RAR, TCS). Adding them changes the block's contract, which is exactly
  what "verbatim reuse" was supposed to avoid. And 4-bit lanes see `x` modulo
  16, so a horizontal gradient cannot span the screen and `x < 81` cannot even
  be expressed. A GPU whose demo is "a sawtooth" is a weaker demonstration of
  predication than one that draws a checkerboard.
* **Two lanes is still SIMD.** G1-2L keeps everything that matters
  (8-bit coordinates, logic ops, predication, identical proofs) and halves the
  lane cost. It pays in picture quality: shader pixels are 8 x 2 screen pixels,
  an aspect ratio of 4:1, so patterns look like thick bars. It is the right
  *fallback* if Yosys says G1 does not fit (section 6).
* **One lane is not a GPU.** One lane, one instruction stream, is a scalar
  CPU with a VGA generator attached; there is nothing for predication or
  non-interference to mean.

**Recommendation.** Specify **G1 as sketched (4 lanes x 8 bits)** because it is
the smallest design that has *all three* GPU ideas at full strength and can
draw every golden shader, **but make `lanes` (2 or 4) and `W` (4 or 8)
construction parameters from the first slice** so that G1-2L and a 4-bit
instance fall out for free, and **pre-register G1-2L as the fallback** with an
explicit trigger: if Yosys `stat` on the written Verilog exceeds the area the
owner is prepared to buy (open question O1), build the 2-lane instance instead
of redesigning. The 4-bit instance is kept only as a fast test configuration
and as a way to cite Ingot-4 receipts (open question O2 asks the owner whether
G0 should be built as a product anyway). The recommendation is not silent: the
numbers are the table above, and section 11 lists the owner decisions that can
overturn it.

One honest caveat: **the issue text estimates 1,000-1,500 cells for G1; this
spec estimates ~1,740-1,900.** The difference is almost entirely the four
register files (4 lanes x 118 cells = 472) and four 8-bit ALUs with their
result muxes (about 660). If the owner wants a one-tile chip, the fallback is
the answer, not a smaller estimate.

---

## 2. The instruction set (ISA)

### 2.1 State and conventions

Per lane (`k = 0..3`, `W = 8`):

| Name | Width | Meaning |
|---|---:|---|
| `r0..r3` | 4 x 8 | general registers, reset to 0 |
| `m` | 1 | mask: 1 = lane active. Stored inverted as `moff` so that the all-zero reset value means "active" (section 3.5) |
| `c` | 6 | colour register: `c[5:4]` = red, `c[3:2]` = green, `c[1:0]` = blue |
| `d` | 6 | display copy of `c`, loaded once per group (section 3.2) |

Shared:

| Name | Width | Meaning |
|---|---:|---|
| `done` | 1 | set by `END`; freezes lane state until the next group |
| `byte` | 8 | the instruction on `rom_data` this clock |
| `t` | 4 | slot number in the group = `h[3:0]` = the ROM address |
| `g` | 6 | group number in the line = `h[9:4]`, 0..39 on the visible part |
| `y` | 8 | `v[8:1]`: the line number divided by 2, 0..239 on the visible part |
| `f` | 8 | frame counter, wraps modulo 256 |

**Read-only inputs**, read by `RDS` (below): lane `k` sees
`X = 4*g + k` (0..159), `Y = y`, `F = f`, `LANE = k`. Only `X` differs between
lanes (and `LANE`, a constant per lane); `Y` and `F` are the same wires for all
four. There is no instruction that *writes* them.

**Execution rule.** Exactly **one instruction retires per clock**, every
clock, one byte each (so ING00 section 6.2's id
`gate.clocking.one-instruction-per-cycle` is *true* for this chip, unlike for
Ingot-4). Slot `t = 0` is the first instruction of a **group**; slot 15 is the
last. A group is 16 clocks.

### 2.2 Encoding

One byte. The top bits select a format:

```text
 bit  7 6 5 4 3 2 1 0
      0 o o o d d s s    two-register ops   rd <- rd OP rs          (0x00 - 0x7F)
      1 0 d d i i i i    LDI rd, imm4                                (0x80 - 0xBF)
      1 1 0 0 d d k k    unary on rd: SHL / SHR / NOT / SWP          (0xC0 - 0xCF)
      1 1 0 1 d d s s    RDS rd, sel   (read X / Y / F / LANE)       (0xD0 - 0xDF)
      1 1 1 0 0 0 s s    OUT rs                                      (0xE0 - 0xE3)
      1 1 1 0 0 1 0 0    MSET    1 1 1 0 0 1 0 1    MNOT             (0xE4, 0xE5)
      1 1 1 1 1 1 1 1    END                                         (0xFF)
      every other byte   NOP (reserved)                             (0xE6 - 0xFE)
```

`dd` is the destination register number, `ss` the source register number.
**Every byte decodes** (there is no illegal instruction): reserved codes are
`NOP`, exactly as Ingot-4 decodes bytes outside its subset as `NOP` (PF46
section 4.3, PF46d D7). `0x00` is `MOV r0, r0`, a true no-op, so an
unprogrammed ROM that reads zeros does nothing, as PF46d D5 requires.

### 2.3 Instruction table, per lane

"Predicated" means: the write happens only if the lane's mask is active
(`m = 1`) at that clock. `m_eff` below is the mask as the instruction sees it
(it is forced to 1 at slot 0, section 2.4). `a`, `b` are the old values of
`rd`, `rs`; all arithmetic is modulo 256; `<` is unsigned.

| Byte | Mnemonic | Semantics in lane `k` (when the clock is not blocked by `done`) | Predicated? |
|---|---|---|---|
| `0 000 dd ss` | `MOV rd, rs` | `rd <- b` | yes |
| `0 001 dd ss` | `ADD rd, rs` | `rd <- a + b` | yes |
| `0 010 dd ss` | `SUB rd, rs` | `rd <- a - b` | yes |
| `0 011 dd ss` | `AND rd, rs` | `rd <- a AND b` | yes |
| `0 100 dd ss` | `OR rd, rs` | `rd <- a OR b` | yes |
| `0 101 dd ss` | `XOR rd, rs` | `rd <- a XOR b` | yes |
| `0 110 dd ss` | `CMPEQ rd, rs` | `m <- m_eff AND (a == b)` | no (it *is* the mask update) |
| `0 111 dd ss` | `CMPLT rd, rs` | `m <- m_eff AND (a < b)` | no |
| `1 0 dd iiii` | `LDI rd, imm4` | `rd <- 0000:imm4` (zero-extended 0..15) | yes |
| `1100 dd 00` | `SHL rd` | `rd <- (a << 1) mod 256` | yes |
| `1100 dd 01` | `SHR rd` | `rd <- a >> 1` (logical) | yes |
| `1100 dd 10` | `NOT rd` | `rd <- NOT a` | yes |
| `1100 dd 11` | `SWP rd` | `rd <- {a[3:0], a[7:4]}` (swap nibbles) | yes |
| `1101 dd 00` | `RDS rd, X` | `rd <- 4*g + k` | yes |
| `1101 dd 01` | `RDS rd, Y` | `rd <- y` | yes |
| `1101 dd 10` | `RDS rd, F` | `rd <- f` | yes |
| `1101 dd 11` | `RDS rd, LANE` | `rd <- k` | yes |
| `111000 ss` | `OUT rs` | `c <- b[5:0]` (low six bits of `rs`) | yes |
| `0xE4` | `MSET` | `m <- 1` | no |
| `0xE5` | `MNOT` | `m <- NOT m_eff` | no |
| `0xFF` | `END` | `done <- 1`; the instruction itself changes no lane state | no |
| other | `NOP` | nothing | n/a |

Design notes, so the table reads as a design and not a list:

* **Two registers, one destination (`rd <- rd OP rs`).** The lane regfile has
  two read ports (`rd`, `rs`) and one write port. A three-operand form would
  need 6 more instruction bits.
* **`LDI` builds only 0..15.** A full byte constant is `LDI r,hi; SWP r; LDI s,lo;
  OR r,s` (four instructions); a high-nibble constant is two (`LDI` then `SWP`).
  This keeps a constant down to one byte per instruction, so no instruction ever
  needs a second byte, so there is no instruction register and no phase flop
  (Ingot-4 spends 9 flops on those).
* **Comparison is built from the arithmetic.** `CMPLT` is the borrow of
  `a - b` (the adder already computes it); `CMPEQ` is "`a XOR b` is zero".
  Neither needs a flags register.
* **`OUT` keeps the low six bits.** A colour is `RRGGBB`; `OUT` of `0xFF` is
  white (63), `OUT` of `0x30` is red. Because `OUT` is predicated, a masked lane
  *keeps its previous colour*.
* **`END` is optional but cheap.** The group is 16 clocks no matter what. `END`
  (one flop, about five cells) makes the bytes after it irrelevant, so a ROM
  image may be shorter than 16 bytes and the pins carrying unused addresses may
  float. Without `END`, padding with `0x00` is equivalent.

### 2.4 The mask, defined exactly

The mask is deliberately the simplest thing that is still predication.

```text
 at slot 0 (t = 0), before the instruction executes:   m_eff = 1   (every group starts all-active)
 at every other slot:                                   m_eff = m
 after the instruction:                                 m  <- result of the table above (default: m_eff)
```

* `CMPEQ`/`CMPLT` **AND** their condition into the mask. So a compare inside an
  active `if` narrows the set of active lanes, and nesting *downward* works:
  `if A { if B { ... } }` is `CMP A; CMP B; ...`.
* `MSET` restores all lanes (it is "endif" at depth one).
* `MNOT` is `else`: it inverts the mask. It is only correct at depth one: if an
  outer condition had already switched a lane off, `MNOT` switches that lane
  back **on**. This is defined, not undefined, and is the price of having no
  divergence stack (section 1.2). A shader that needs a nested `else` must
  compute a combined condition (`CMP` on an arithmetic combination) instead.
* `END` is not predicated, and is the *only* instruction that stops lanes: after
  it, every state-changing enable is held low until slot 0 of the next group.

Worked example: `if (x < 81) colour = red else colour = blue` (golden S6):

```text
   lane:         0 (x=80)   1 (x=81)   2 (x=82)   3 (x=83)      (group 20)
   CMPLT r0,r1     m=1        m=0        m=0        m=0         x < 81 ?
   OUT r2 (red)    c=red      c=old      c=old      c=old       only lane 0 writes
   MNOT            m=0        m=1        m=1        m=1
   OUT r3 (blue)   c=red      c=blue     c=blue     c=blue
```

### 2.5 Shader validity (the one rule the hardware does not enforce)

Registers are reset only by `rst`, **not cleared per group** (clearing 128 bits
per chip would cost about 128 cells; section 6). So an unwritten register holds
whatever the lane computed on the *previous* group. To keep a colour a pure
function of `(x, y, frame)` a shader must obey:

> **Define-before-use.** A register may be read only after it has been written
> by an instruction that executed with `m_eff = 1` in **every** lane, that is,
> by a write that is not preceded in the program by an unrestored `CMP`/`MNOT`.

The ROM validator (a Rust function in the lock-step crate, section 9) checks
this statically on the straight-line program; a violating shader is rejected,
and the golden shaders pass. The hardware behaviour for a violating shader is
still defined (the stale value is read), only not *useful*. In S6 above, `r1`,
`r2`, `r3` are all loaded *before* the `CMPLT` for exactly this reason.

---

## 3. Microarchitecture

### 3.1 Block diagram

```text
  rom_data[7:0] (ui_in)                              hold (uio[6])
        |                                                |
        |    +----------------- vga-timing (new brick) --v----------------------------+
        |    |  h: 0..799 (10b)   v: 0..524 (10b)   f: 0..255 (8b)                      |
        |    |  t = h[3:0]  g = h[9:4]  y = v[8:1]     hs_dec  vs_dec  active_dec       |
        |    +---+-------------+-----------+------------------+---------------+--------+
        |        | t (=rom_addr, uio[3:0])   | g,y,f (shared)   | start, dload  | decodes
        v        v             v           v                  v               |
  +-----------------+     control lines (shared, one decoder)                    |
  |  decode (shared)|---> op, rd, rs, imm4, sel, we, out_we, cmp_eq, cmp_lt,      |
  |  + done flop    |      mset, mnot  (all state-changing lines AND NOT done)    |
  +-----------------+                                                             |
        |                                                                         |
        +--> lane 0 ----+                                                         |
        +--> lane 1 ----+   each lane = ig1_lane  (identical module, lane_id k)   |
        +--> lane 2 ----+                                                         |
        +--> lane 3 ----+                                                         |
                  |                                                               |
   inside one lane:                                                               |
        regfile 4x8 (2R1W) --rd,rs--> ALU (add/sub/and/or/xor/shift/not/swp)      |
              ^                             |     \                               |
              |  result mux <-- RDS mux <-- X,Y,F,LANE   compare --> mask unit    |
              +-- write enable = we AND m_eff AND NOT done                        |
        colour c (6 flops, OUT)  --dload-->  display d (6 flops)                  |
                                                  |                               |
   d0 d1 d2 d3 --4:1 mux by h[3:2]--> AND active --> 8 output flops --> uo_out    |
```

### 3.2 Per-lane datapath and the two colour registers

`c` is written by `OUT` while the shader runs; `d` is what the monitor is being
shown. They are separate because group `n+1` is being *computed* while group
`n` is being *displayed* (section 4.2). At slot 15 the value `c` is about to
have after that clock (the D input of the `c` flops, so the very last `OUT` is
included) is copied into `d` (`dload = (t == 15)`). Four 6-bit `d` registers,
a 4:1 mux selected by `h[3:2]`, and a gating AND with `active` produce the six
colour bits. This is "colour shifted out as the beam passes" (ING00 section
2.1) done with a mux instead of a shift register: it needs no shift control
and is 18 cells for the mux against about 36 for a shifter.

### 3.3 Shared fetch, decode and program counter

The Ingot-4 core spends a PC, an incrementer, a 3-deep return stack, a phase
flop and an 8-bit instruction register on fetch (PF46d: `u_pc` 31 cells,
`u_stack` 97 cells, IR/phase/HALTED 10 flops). **Ingot-G1 needs none of them**
and this spec amends ING00 section 2.1's "shared fetch/decode/PC (from
Ingot-4)" accordingly:

* There are no jumps, so the program counter is a counter that starts at 0 each
  group and counts to 15. The pixel counter `h` already does that: **`t = h[3:0]`
  is the shader PC and the ROM address.** Group alignment survives the line
  wrap for a reason worth teaching: a line is **800 clocks = 50 x 16**, so
  `h[3:0]` is 15 at `h = 799` and 0 at `h = 0`.
* There are no two-byte instructions, so there is no phase and no IR.
* What *is* reused from Ingot-4 is its **external-ROM contract** (PF46 section
  7.2, PF46d section 8): the ROM is outside the netlist; `rom_addr` is a pure
  function of flops; `rom_data` must be a pure function of `rom_addr` valid
  before the next rising edge; an unprogrammed address reads `0x00` (`NOP`); the
  core's only data-dependent input from it is the byte pins. The id
  `gate.memory.external-rom-combinational` (ING00 section 6.2) applies.
* The decoder is a new module built with the *recipe* of `ingot4-netlist`'s
  decoder (AND/OR/NOT networks over the byte; every output gated by "running"),
  with the gating signal `NOT done` in place of `NOT halted`. It is generated
  from the ISA table of section 2.3 (ING01 section 4.4 `isa-table`; G1 is its
  first chip whose table starts as data).

### 3.4 Where each block comes from

"As is" means the existing function is called with no change. "Param" means
an existing, width-generic function is called with new parameters. "New" means
code that does not exist. Paths are on `main`.

| Block | Cells (est.) | Source | Class |
|---|---:|---|---|
| Ripple adder `W = 8` (inside lane ALU) | 40 | `hnl-builder::datapath::ripple_adder` (`code/packages/rust/hnl-builder/src/datapath/arith.rs`; 5W cells) | Param |
| Subtractor conditioning (invert `b`, carry-in) | 12 | `datapath::subtractor` recipe (6W + 2) | Param |
| Equality / zero-detect for `CMPEQ` | 8 | `datapath::is_zero`, `datapath::equal` | As is |
| Result mux per bit | 80 | `datapath::mux_tree` ((N-1)W `MUX2`) | Param |
| Lane register file `4 x 8`, 2 read, 1 write | 118 (32 flops) | `datapath::regfile` (builder is parametric in regs, width, ports; **not** `ingot4_netlist::regfile`, whose `REGFILE_CFG` is fixed at 16 x 4) | Param |
| Lane ALU module `ig1_lane_alu` | ~164 | recipe of `ingot4-netlist/src/alu.rs` (one shared adder with operand conditioning, one-hot op lines), but that module is hard-wired to `NIBBLE = 4` and has no logic ops, so it **cannot** be reused at 8 bits | New (recipe reused) |
| `RDS` mux (X, Y, F, LANE) | ~24 | `datapath::mux_tree` | Param |
| `register` with write enable (`c`, `d`, `moff`) | 2 cells per bit | `datapath::register` | As is |
| `h`, `v`, `f` counters | 59 / 60 / 32 | `datapath::up_counter` (4W cells; load = wrap) | Param |
| Constant compares for the sync/active decode | ~60 | `datapath::equals_const` and comparisons | Param |
| Output registers (8 `DFF_R`) | 8 | `NetlistBuilder::dff_r_bus_into` | As is |
| **`vga-timing` brick** (counters + decode + the contract) | ~190 | composes the three rows above; has its own README, spec model, proof template (ING01 section 4.1) | **New brick** |
| **Mask unit** `ig1_mask` (`moff`, forcing at slot 0, `CMP`/`MSET`/`MNOT` update, write-enable gating) | ~10 per lane | tiny; a brick so it has a contract and a sabotage set | **New brick** |
| Shared decoder `ig1_decoder` | ~70 | recipe of `ingot4-netlist/src/decoder.rs` (78 cells for 21 opcodes) | New (recipe reused) |
| ROM validator, shader assembler | n/a | Rust tool, section 9 | New |
| `hnl-flat`, `hnl-aig`, `hw-proof`, `drat-check`, `bit-blaster`, `hnl-verilog`, `hardware-vm::hnl`, `vcd-writer` | n/a | kit crates, used unchanged | As is |
| `cpu-lockstep` | n/a | its `Oracle` trait and `ArchState` are Ingot-4-shaped (`REGISTER_COUNT = 16`, `acc`, `stack`): **needs a generic state type or a G1-local harness** (slice S7); no change to the 4-bit adapters | Param (design call) |
| PC, return stack, IR, phase, `jcn_taken`, `acc_cy` | n/a | Ingot-4 blocks **not used** by G1 (`acc_cy` is used only by the optional G0 instance) | Not used |

### 3.5 State inventory and flip-flop count

| State | Flops | Reset value |
|---|---:|---|
| `r0..r3` x 4 lanes | 128 | 0 |
| `moff` x 4 lanes (mask stored inverted, so reset = active) | 4 | 0 |
| `c` x 4 lanes | 24 | 0 |
| `d` x 4 lanes | 24 | 0 |
| `h` (10), `v` (10), `f` (8) | 28 | 0 |
| `done` | 1 | 0 (running) |
| output registers: 6 colour + hsync + vsync | 8 | 0 |
| **Total** | **217** | |

(Ingot-4 at `W = 8`: 113. G1 is about 1.9x in state, 2.2x in cells.) **Reset**
is Ingot-4's convention (PF46d section 7): asynchronous, active high inside,
all flops, the wrapper inverts `rst_n`. After reset, `h = v = f = 0` and the
first slot executes on the first clock. The reset pin values at the pins are
not pulses a monitor can lock to; the first visible frame is the first complete
frame after reset (section 4.5).

### 3.6 Critical path (to be measured, not claimed)

`h` flop -> `uio[3:0]` pad -> external ROM -> `ui_in` pad -> decoder -> regfile
read mux -> 8-bit ripple adder -> result mux -> regfile write-enable mux ->
flop. Inside the chip this is roughly 30 gate levels, a few nanoseconds; the
period is 39.7 ns at 25.175 MHz. The pads and the external ROM dominate, not our
gates. If the owner's board cannot answer a ROM read inside the period, the
relaxation is a registered instruction byte (8 flops, plus one extra decode of
the "next" address), which costs about 25 cells and shifts the whole group by
one clock (open question O5). The base design follows Ingot-4's same-clock ROM
because that is the contract already written and tested. **Caveat:** PF46
section 7.2 judged the same-clock round trip "trivially true at the slow clocks
(kHz to low MHz) a demo board supports"; at 25 MHz it is *not* trivial (two pad
delays and the ROM's access time inside 40 ns), so this is the one assumption
inherited from Ingot-4 that does not carry over for free, and O5 is the
question that most affects the board design.

---

## 4. Timing

### 4.1 The VGA 640x480 at 60 Hz numbers

These are the standard timing for that mode (VESA; every VGA monitor accepts
it). Horizontal numbers are in pixel clocks, vertical numbers in lines.

| | Active | Front porch | Sync pulse | Back porch | Total | Sync polarity |
|---|---:|---:|---:|---:|---:|---|
| Horizontal | 640 | 16 | 96 | 48 | **800** | negative (low during the pulse) |
| Vertical | 480 | 10 | 2 | 33 | **525** | negative |

* Pixel clock: **25.175 MHz** nominal. Line rate 25.175 MHz / 800 = 31.469 kHz;
  frame rate 25.175 MHz / (800 x 525 = 420,000) = **59.94 Hz**. With the
  commonly substituted 25.200 MHz the frame rate is exactly 60.000 Hz and the
  clock is 0.1% high.
* **Tolerance.** The standard allows about +/-0.5% on the pixel clock; monitors
  are in practice more tolerant, and 25.2 MHz is widely used. These figures are
  from the VESA mode and common practice, **not** from a measurement of the
  owner's monitor: the real tolerance is an owner/hardware check (O4).
* **What clock a Tiny Tapeout design can run.** The Tiny Tapeout demo board
  supplies `clk` from a microcontroller whose clock generator can be set near
  25.175 MHz, and the community VGA designs run at that clock. The *maximum*
  clock, and the exact tolerance of the board's PLL, must be re-verified against
  the current Tiny Tapeout documentation before commitment (the same rule as
  PF46 section 14.3 item 6). A design at 25 MHz has a 40 ns period, which is
  loose for ~30 gate levels of sky130 logic.
* The design runs from `clk` directly and uses **one clock** (no clock
  divider): one pixel clock = one instruction clock.

### 4.2 Pixel replication and the shader clock budget

Four lanes are four pixels computed together. A **group** is the set of pixels
one pass of the shader covers. If a shader pixel is `R` screen pixels wide, the
four lanes together cover `4R` screen pixels, which the beam takes `4R` clocks
to cross. The shader has exactly that long:

```text
   budget B  =  lanes x R  =  clocks per group  =  instructions per shader
```

| `R` (screen px per shader px, horizontal) | Budget `B` (4 lanes) | Shader columns per line | Largest `x` | Fits an 8-bit `X`? |
|---:|---:|---:|---:|---|
| 1 | 4 | 640 | 639 | no (10 bits) |
| 2 | 8 | 320 | 319 | no (9 bits) |
| **4** | **16** | **160** | **159** | **yes** |
| 8 | 32 | 80 | 79 | yes (7 bits), but needs a 5-bit PC and a 32-byte ROM |

`R = 4` is forced from both sides: `R <= 2` gives too small a budget **and** an
`X` that does not fit in a byte; `R = 8` leaves the picture 80 pixels wide for
a 32-instruction budget the golden shaders do not need. **`R = 4`, budget 16**
is the design. Vertical replication `R_y = 2` (each shader row is two screen
lines) makes `y` fit a byte: 480 / 2 = 240 rows, 0..239. It does not change
the budget, because the shader still runs on every screen line (there is no
line buffer to reuse a computed row).

The arithmetic, end to end:

```text
   clocks per line                       800
   clocks per frame                      800 x 525 = 420,000
   active screen pixels per frame        640 x 480 = 307,200
   shader pixels per frame               160 x 240 =  38,400   (each 4 x 2 screen pixels)
   groups per visible line               640 / 16  =  40       (each 16 clocks = 4 lanes x 4 px)
   clocks spent computing visible groups 40 x 16   = 640 of 800 per line (160 spare, in blanking)
   instruction slots per group           16
   instruction slots per lane per shader pixel   16     (every lane runs all 16 slots for its one pixel)
   instruction slots per screen pixel    16 / 16 screen px per group x 4 lanes = 4
   lane-operations per second            4 lanes x 25.175 M = 100.7 M
   ROM bandwidth                         1 byte per clock = 25.175 MB/s
```

The spare 160 clocks per line (and 45 spare lines per frame) cannot buy a longer
shader, because there is no buffer to hold the extra work.

**The pipeline** (this is the part that is easy to get wrong). Group `n` of a
line is *computed* during stored clocks `h in [16n, 16n+16)` and *displayed*
during `[16n+16, 16n+32)`. So the stored counters `(h, v)` **lead** the
canonical VGA coordinates `(h', v')` by one group, `h' = h - 16`:

```text
   stored h:   0      16     32            640    656
   compute:    g0     g1     g2    ...     g39    --
   display:    --     g0     g1    ...     g38    g39        (display window h in [16, 656))
   canonical:  h'=-16 h'=0                         h'=640
```

* The first group of a line is computed in the last 16 clocks of the previous
  canonical line's back porch. `v` increments at the stored wrap (799 to 0), so
  the line index `y` the shader sees during that pre-roll is already the next
  line's; `f` increments with `v`'s wrap, so a frame is drawn with one `f`.
* All **decode constants are written in stored coordinates** (canonical + 16):
  display window `[16, 656)`, hsync low for `h in [672, 768)`, which is the
  canonical `[656, 752)`. They cost nothing; they are different constants.
* The output registers delay every pin by one clock; because the delay is the
  same for hsync, vsync and colour, **no relative timing at the pins changes**.
* **Documented deviation.** `v` changes at stored `h = 0`, which is canonical
  `h' = 784` (inside the back porch, 16 clocks before the canonical line
  start), so the **vsync edges lead the canonical position by 16 clocks**.
  Monitors that lock on the pulse width and rate do not care; an exact
  alignment costs about 30 more cells (O6).

### 4.3 What happens if the shader is longer than the budget

This is defined, in three layers:

1. **It cannot be fetched.** The ROM address is the 4-bit `t = h[3:0]`. Slots
   0..15 are the only addresses the chip ever puts on `uio[3:0]`; a 17th byte is
   not unreachable by accident, it has no address.
2. **The tool refuses it.** The ROM image type (`ShaderImage::new`) returns
   `Err(TooLong)` for more than 16 bytes, and the assembler reports the
   byte count against the budget. A hand-built ROM that is longer is not a
   program the chip knows about: bytes 16.. are never read.
3. **The chip does not slip.** The group is a fixed 16 clocks; an `END` before
   slot 15 simply makes the rest idle; there is no "shader ran late and the
   colour is not ready" state, because the display copy `d` is loaded at slot 15
   **whatever** `c` holds. A shader that has not finished writing `c` by slot 15
   displays the colour it had written *so far* (and the previous group's colour
   in a lane that never executed `OUT`): wrong, but deterministic and
   documented, and a function of the ROM, not of timing.

### 4.4 Sync and blanking in stored coordinates

```text
   hsync_n  = NOT ( 672 <= h < 768 )                 low for 96 clocks of every 800
   vsync_n  = NOT ( 490 <= v < 492 )                 low for 2 lines of every 525
   active   = ( 16 <= h < 656 ) AND ( v < 480 )      colour passes; otherwise the colour pins are 0
   rom_addr = h[3:0]     start = ( h[3:0] == 0 )     dload = ( h[3:0] == 15 )
   g = h[9:4]   y = v[8:1]   (the shader's x for lane k is 4*g + k)
   next h   = (h >= 799) ? 0 : h + 1        (self-correcting: any h >= 800 goes to 0)
   next v   = (h >= 799) ? ((v >= 524) ? 0 : v + 1) : v
   next f   = (h >= 799 AND v >= 524 AND NOT hold) ? f + 1 : f
```

Blanking: during `NOT active` the colour pins are held at 0 (black), as a
monitor requires. The visible area is exactly `640 x 480` screen pixels.

### 4.5 Reset and the first frame

After reset `h = v = f = 0`; hsync/vsync pins are the registered decode of the
reset counters (high: inactive). The first frame drawn is `f = 0`. A monitor
needs a few frames to lock, so the first visible frame is not special; no
"valid" pin is provided.

---

## 5. Pin map (Tiny Tapeout profile)

The Tiny Tapeout project interface is fixed: `ui_in[7:0]` (inputs),
`uo_out[7:0]` (outputs), `uio[7:0]` (bidirectional, with `uio_oe`/`uio_out`),
`clk`, `rst_n`, `ena`. As for PF46 section 7.2, **limits must be re-verified
against the current Tiny Tapeout documentation and the target shuttle before any
commitment.**

```text
 uo_out[7:0]   OUT   VGA, in the "Tiny VGA" PMOD order (see the check below):
                       uo_out[0] = R1   uo_out[1] = G1   uo_out[2] = B1   uo_out[3] = vsync_n
                       uo_out[4] = R0   uo_out[5] = G0   uo_out[6] = B0   uo_out[7] = hsync_n
                     (R1 = c[5], R0 = c[4], G1 = c[3], G0 = c[2], B1 = c[1], B0 = c[0])
 ui_in[7:0]    IN    rom_data: the shader byte for rom_addr (the ROM contract of PF46d section 8)
 uio[3:0]      OUT   rom_addr = h[3:0]        (the shader PC; 16 addresses)
 uio[4]        OUT   grp: high during slot 0 (group start; lets a microcontroller ROM resynchronise)
 uio[5]        OUT   frm: high for one clock when the frame counter increments (new frame)
 uio[6]        IN    hold: while high, the frame counter does not advance (a still image)
 uio[7]        IN    reserved; tie low
 uio_oe        = 0011_1111     (bits 5:0 outputs)
 clk           IN    pixel clock, 25.175 MHz nominal
 rst_n         IN    active-low reset (the wrapper inverts it to the core's `rst`)
 ena           IN    unused
```

* **The VGA output order is from memory of the Tiny Tapeout "Tiny VGA" PMOD
  and of the community VGA designs that use it** (two bits per channel, with
  the sync wires sharing the byte). No file in this repository records it, so it
  is **an owner check** (O3) against the PMOD's schematic before the package
  slice. The core is unaffected: the wrapper is a renaming layer and the
  core exposes `{r[1:0], g[1:0], b[1:0], hsync_n, vsync_n}`.
* **Why 6-bit colour.** It is what the PMOD can display: 2 bits per channel,
  64 colours. `OUT` keeps the low six bits of a register, so a lane's byte is
  `xxRRGGBB`.
* **How the shader reaches the chip.** The ROM is read **every clock**, a byte
  for each of the 16 slots of every group, i.e. continuously, not once per
  frame. This is the Ingot-4 external-ROM scheme (PF46 section 7.2 option B: a
  ROM outside the chip, chosen there so any program can run). A microcontroller
  or a 16-byte memory can act as the ROM. A *once-per-frame load into an on-chip
  shader store* would need 128 more flops plus load logic (about 260 cells) and a
  load protocol on the pins; it is rejected for G1 and only worth revisiting if
  the board cannot do same-clock ROM (O5). A *hard-wired on-chip shader* is the
  PF46 Option A shape (about 60-100 cells for 16 bytes) and cannot run a
  different shader after tape-out; rejected for the same reason PF46 rejected it.
* `grp` and `frm` are debug and handshake aids; with `ui_in` fully used by
  `rom_data` and `uo_out` fully used by VGA, `uio` is the only place left.
  A shader switch (the ROM's content changing) should happen right after `frm`;
  the bytes of a shader changing mid-frame are legal (the chip reads whatever
  the pins say) and just draw a mixed frame.

---

## 6. Area estimate

### 6.1 Method

Cell counts use the same unit as `ingot4-netlist/README.md` ("Cell and
flip-flop counts"): **one HNL cell per gate or flip-flop**, flattened. Each block
is costed from either (a) a **formula the kit already tests** (`hnl-builder`
README table: ripple adder 5W, mux tree (N-1)W, register 2W, up-counter 4W,
register file derived below) or (b) **scaling an Ingot-4 block of the same job**
(the ALU: 109 cells for 4 bits and 13 ops, about 27 cells per bit). Control
logic is costed by analogy with the decoder (78 cells for 21 opcodes). The
measured Ingot-4 total is 803 cells and 113 flops at `W = 8`, of which 133 cells
are glue (58 of them `BUF`, which synthesis removes); a similar overhead is
applied to G1 as a **+10% glue allowance**.

### 6.2 Per-lane estimate (G1: W = 8)

| Part | Derivation | Cells | Flops |
|---|---|---:|---:|
| Register file 4 x 8, 2R1W | 4 regs x 8 bits x (`MUX2` + `DFF_R`) = 64; write decoder 6; two read trees 2 x 3 x 8 = 48 (check: the same formula gives the builder's published `8x4 1R1W = 103`) | 118 | 32 |
| ALU and result mux | adder 40 + operand conditioning 12 + `AND`/`OR`/`XOR` 24 + `NOT` 8 + 11-input result mux 80 | 164 | 0 |
| `RDS` mux | 4:1 of 8 bits, 3 `MUX2` per bit | 24 | 0 |
| Compare (`<` from the adder borrow, `==` from XOR + zero detect) and mask logic | 8 + 4 + `moff` update 6 | 18 | 1 |
| Write-enable and `OUT` gating | | 4 | 0 |
| `c` (6) and `d` (6), each `MUX2` + `DFF_R` per bit | | 24 | 12 |
| **Lane** | | **352** | **45** |

### 6.3 Shared estimate

| Part | Cells | Flops |
|---|---:|---:|
| `h` counter (10, load at wrap) incl. terminal compare | 59 | 10 |
| `v` counter (10), enable = `h` wrap | 60 | 10 |
| Frame counter (8) with `hold` | 34 | 8 |
| Sync / active decode (constant compares) | 60 | 0 |
| Decoder (about 45 byte patterns, about 25 control lines) | 70 | 0 |
| `done` flop and gating | 6 | 1 |
| Colour 4:1 mux (6 bits), active gating, output registers (8) | 32 | 8 |
| `start` / `dload` strobes, misc | 8 | 0 |
| **Shared** | **329** | **37** |

### 6.4 Totals and alternatives

| Instance | Lanes x W | Cells before glue | With +10% glue | Flops |
|---|---|---:|---:|---:|
| **G1** | 4 x 8 | 4 x 352 + 329 = **1,737** | **~1,910** | 217 |
| G1-2L | 2 x 8 | 2 x 352 + 317 = 1,021 | ~1,120 | 127 |
| G0 | 4 x 4, Ingot-4 blocks | 4 x 219 + 359 = 1,235 | ~1,360 | 157 |
| G0-2L | 2 x 4 | about 790 | about 870 | 97 |

(G0 per lane: `ingot4_alu` 109 + `acc_cy` 10 + 4 x 4 regfile 50 + operand and
write muxes 12 + `RDS` 12 + mask 10 + `c` 8 + `d` 8 = 219; its decoder is the
Ingot-4 decoder 78 plus about 30 for the new ops.)

**Range and confidence.** The ALU is the least certain line (Ingot-4's ALU has
a more complex op set per bit than the cheap bitwise ops added here, but a
wider result mux); call the G1 total **1,500-2,300 cells before glue-removal**.
Tiny Tapeout's "tile" is on the order of a thousand to two thousand standard
cells (PF46 section 7.2, from memory), so G1 is **one tile at best and probably
two**, G1-2L probably one. **None of this is a measurement.**

### 6.5 The rule

**Yosys `stat` on the Verilog that `hnl-verilog` writes decides the real
number** (PF46 section 9, "Honest accounting"), before any package decision, and
the Tiny Tapeout tile limits are re-read from the current documentation at that
time. This section is replaced by that figure when it exists. The fallback
trigger of section 1.3 is evaluated against *that* figure, not against this one.

---

## 7. Proof plan (VER18 terms)

The rungs are those of VER18 section 2 / VER31 section 4:
`tested < bounded(N) < exhaustive < checked < proved`. **Hardware tops out at
`checked`, never `proved`**, until the DRAT-to-LRAT kernel work (#20814) closes
the tool-trust items. Everything below is a plan; "reaches" means "can reach if
the check passes".

### 7.1 Principles reused from `ingot4-proofs`

`code/programs/rust/ingot4-proofs` is the template for the G1 proofs program
(`ingotg1-proofs`): one `*_spec.rs` per block, a `blocks.rs`, a `cli.rs`, a
receipts directory (`receipts/blocks.txt`, `receipts/cpu.txt`) and an
`evidence/hw-claims.json`. Three of its rules carry over unchanged:

* **Each specification is written twice**: against `BvDomain` (so it runs
  concretely and as an AIG) and as plain integer code with no shared helper,
  and the two are compared too (the `*_native` functions).
* **Every proof ships a sabotage control** that must be *rejected*, and the
  counterexample must replay on the concrete simulator (`HW06`). Lessons
  recorded in this repository apply: the control must break the property the
  claim actually checks, not a sibling of it; and the sweep over single-cell
  mutants of the generated netlist finds dead logic that functional tests miss
  (`lessons.d/a-single-cell-mutation-sweep-over-generated-netlists-finds-dead-logic-that.md`),
  so the G1 plan includes that sweep for the lane module and the timing brick.
* **The module is the top** of each block proof: ports are the module's.

### 7.2 The obligations

| # | Claim | Method (VER18) | Domain / size | Sabotage control (must be rejected) | Rung reached |
|---|---|---|---|---|---|
| P1 | **Lane ALU** equals its spec for every `(op, a, b)` | `enumerated`, `domain: full`, plus `sat-drat` miter | 4 op bits + 8 + 8 = 2^20 inputs; limit is 2^30 patterns | change `ADD` carry-in; swap `SHL`/`SHR`; make `CMPLT` signed | `exhaustive` and `checked` |
| P2 | **Decoder** is total and correct: every byte 0..255 yields the table row of section 2.3 (reserved bytes are `NOP`, `done` gates every state-changing line) | `enumerated`, `domain: full` + miter | 2^8 x 2 (`done`) = 512 | drop one reserved code to a real op; ignore `done` | `exhaustive` and `checked` |
| P3 | **Lane step** (registers, `c`, `moff`) equals the scalar spec `lane_step` for all state and inputs | `sat-drat` miter on the `ig1_lane` module with `lane_id` a *free input* | state 45 bits + byte 8 + `g` 6 + `y` 8 + `f` 8 + lane 2 + `start` etc. = about 80 bits: SAT, not enumeration | in the lane, wire `OUT` to the wrong register field | `checked` |
| P4 | **Mask semantics**: for every lane, every state and every byte: (M1) a predicated op with `m_eff = 0` leaves `r0..r3` and `c` unchanged; (M2) with `m_eff = 1` the result equals the unpredicated scalar result; (M3) the mask update table of section 2.4 (including forcing at `t = 0`, `CMP` as AND, `MNOT` as invert, `MSET`); (M4) after `END` nothing changes until `t = 0` | `sat-drat` miter of the lane (or the whole array) against the **vector machine** of 7.4 | as P3 | write `c` ignoring the mask; make `CMP` replace rather than AND; let `MNOT` read the raw `m` instead of `m_eff`; make `END` not freeze `OUT` | `checked` |
| P5 | **Lane non-interference** (7.3) | structural check + 2-copy SAT miter, 12 ordered pairs | flat top netlist, about 2,000 cells, 217 flops | cross-wire lane 0's `r1` read port to lane 1's `rs` mux; feed lane 2's `moff` into lane 3's write enable | `checked` (SAT) and `exhaustive` (the structural check is a total graph traversal) |
| P6 | **Timing contract** (7.5) | next-state and decode functions: `enumerated`, `domain: full`; pin-level run-lengths over the closed orbit: simulation | `(h, v)` = 2^20 states | hsync 95 clocks; `vsync` positive polarity; `h` wrapping at 798 | `exhaustive` for the functions; the orbit check is `tested` or `bounded(N)` as in 7.5 |
| P7 | **Shader budget** (7.6) | structural + exhaustive | 2^10 values of `h` | group wraps at 15 instead of 16 | `exhaustive` |
| P8 | **Reset**: every flop reaches its documented value after one reset clock, including `moff = 0` (active), `done = 0`, `h = v = f = 0` | `reset`, first form (VER18 section 5.3) | all 217 flops | reset the `done` flop to 1 | `checked` |
| P9 | **Whole-array refinement** (stretch): the array module (lanes, decoder, `done`, display regs) with `(byte, g, y, f, t-strobes)` as free inputs refines the vector machine at `K = 1` | `refine` (VER18 section 5.6) cites invariants and the second-form reset | 217 minus timing = 180 flops, one clock per instruction | any P3/P4 sabotage | `checked` (`LABEL_REFINE_OBS` only if a port is observed) |
| P10 | **Hostile ROM**: any 16-byte (or longer) image, any bytes, runs bounded with no panic; reserved bytes `NOP` | tests + P2 | 2^8 per byte; random 16-byte images | n/a | `tested` (the byte semantics themselves are P2) |

### 7.3 Lane non-interference, and why proving one lane then suffices

*Statement.* For lanes `i != j`, the next value of every flop of lane `i`
(`r0..r3`, `moff`, `c`, `d`) is a function of **lane `i`'s own state and the
shared signals only**; lane `j`'s state does not occur. Equivalently, changing
any bit of lane `j`'s state, with lane `i`'s state and every shared signal held
fixed, cannot change lane `i`'s next state or its contribution to any output.

*Why proving one lane suffices (a composition lemma, with its two premises
machine-checked, so it is not an argument by symmetry alone):*

1. **The function of a lane.** All four lanes are instances of the *same*
   module `ig1_lane`, which has `lane_id` as an **input port**. P3 and P4
   prove, for *all* values of every input including `lane_id`, that one
   instance's next state equals the spec `lane_step(own state, shared, k)`.
   Because `lane_id` is free in the proof, the result holds for each of the four
   constants it is tied to. So **the function of every lane is established by
   proving one module once**.
2. **The wiring of the top.** The module `ig1_lane` has, by its port list, no
   input that could carry another lane's state. The *top* netlist decides what
   each port is connected to. P5's structural check walks the flattened top
   netlist and asserts: every net read by lane `i`'s instance is either (a) a
   shared net (a counter output, the byte, a decoder line), or (b) an output of
   lane `i`'s own instance, and `lane_id` is tied to the constant `i`. This is a
   total graph traversal, so it is exhaustive over the netlist.
3. **The miter backs the structural check.** P5 also runs a two-copy SAT
   miter on the flat top, once per ordered pair (12 pairs): two copies of the
   top share every shared input and lane `i`'s state, but lane `j`'s state is
   free to differ; the question is whether any lane-`i` flop's next value can
   differ. UNSAT, certified by DRAT and re-checked by `drat-check`, is the
   machine-checked statement; it does **not** assume symmetry, so a top-level
   wiring mistake that the structural check somehow missed is still caught. Each
   miter is small (about 2,000 cells, 217 flops), so all 12 are cheap.

From (1), (2) and (3): lane `i`'s next state is `lane_step(own, shared, i)` and
depends on nothing else, for each `i`. Proving one *lane module* proves all
lanes' behaviour; the wiring check and the miters are what prove that the four
copies do not touch each other.

The vector-machine proof P9 would imply non-interference too (the spec machine
is a product of independent lane steps), but P5 is kept as its own check: it is
smaller, it works before the Warrant machine exists, and it has its own
sabotage.

### 7.4 The Warrant vector machine (mask semantics)

*What it is.* The specification of the whole shader array, written once and
used twice: as a Rust model on `hw_proof::BvDomain` (`ingotg1-isa`, section 9),
and, when #20811 lands (`machine` and `refines`, VER04w section 15), as a
Warrant `machine` over `Bits<N>` in `contract.ingotg1-isa.step`. The Rust form
comes first (as `ingot4-isa` #20805 preceded the Warrant machine #21020), and
the two are checked equal by one miter (VER04w section 15, "Comparison with the
Rust `BvDomain` ISA").

*Shape (the syntax is illustrative: #20811 owns it).*

```text
   fields   (all Bits<N>, N <= 16, at most 32 fields: VER04w section 15)
     for k in 0..3:  l{k}_r0 l{k}_r1 l{k}_r2 l{k}_r3 : Bits<8>
                     l{k}_moff : Bits<1>     l{k}_c : Bits<6>     l{k}_d : Bits<6>     (7 per lane, 28)
     done : Bits<1>                                                                      (29 fields)
   ext      byte : Bits<8>   g : Bits<6>   y : Bits<8>   f : Bits<8>   t : Bits<4>

   step(state, ext) = state with each lane replaced by  lane_step(l{k}_*, byte, 4*g+k, y, f, k, t)
                      and done by  END_or_hold(...)        <- a record of independent lane steps
```

The vector is **a record of four lane records**, not a 32-bit packed value,
because Warrant `Bits` is capped at 16 (VER04w section 1.1, owner decision 1);
29 fields fit under the 32-field limit. The machine is written at 4 lanes and
`W = 8` only, one Warrant document per configuration, as the Ingot-4 machine is
written at `W = 12` only (VER04w section 15.3). A 2-lane or 4-bit instance is
another document, not a parameter.

*Mask claims as ensures-style statements* (each is also a miter in 7.2 row P4):
`M1` masked-lane retention, `M2` unmasked-lane agreement with the scalar
result, `M3` the mask update, `M4` `END` freezes. The refinement
`refines(netlist, ig1_array_vec, abs, inv, 1)` (P9) uses wiring-only `abs` (the
flop-to-field map) and the invariant `done` implies "nothing changed since
`END`" (inductive, provable by 1-induction) as `inv`.

### 7.5 The timing contract

*Stated in stored coordinates, restated at the pins:*

> **T1 (rates).** `h` counts `0,1,...,799,0,...`; `v` increments exactly when
> `h` wraps, counts `0..524`, wraps; `f` increments exactly when both wrap and
> `hold = 0`.
> **T2 (pulses at the pins).** `hsync_n` is low for exactly 96 consecutive
> clocks every 800; `vsync_n` is low for exactly 2 x 800 consecutive clocks every
> 420,000; both are high otherwise. The visible colour is non-zero only inside
> an `active` window of exactly 640 consecutive clocks on 480 consecutive lines.
> **T3 (porches).** Between the active window and the next `hsync_n` falling
> edge there are exactly 16 clocks, and between the `hsync_n` rising edge and
> the next active window exactly 48; vertically, 10 lines before and 33 after
> the `vsync_n` pulse. (vsync edges lead by 16 clocks, section 4.2.)

*Checks:*

* **T-a: the next-state functions.** The combinational function
  `(h, v, f, hold) -> (h', v', f')` is compared with the spec function of 4.4
  by **enumeration over all 2^20 `(h, v)` values** (and all of `f`/`hold`:
  2^29 patterns, 2^23 words, inside the limit) with `domain: full`, *including
  the unreachable states* `h >= 800`, `v >= 525`: the spec defines them (they
  go to 0), so the property holds from **any** state, and a corrupted counter
  self-heals. Rung `exhaustive`.
* **T-b: the decode functions.** `(h, v) -> (hsync_n, vsync_n, active, start,
  dload, rom_addr)` against the spec, all 2^20 values, `domain: full`. Rung
  `exhaustive`.
* **T-c: the pin-level statement (T2, T3) about the spec machine.** Run the
  *spec* (a few lines of integer code) for two frames (840,000 clocks) and check
  the run lengths and gaps. This is cheap, and `tested`; it is a check that the
  *spec* encodes the VGA numbers, independent of the netlist.
* **T-d: the netlist against the spec at the pins.** Simulate the `vga-timing`
  netlist from reset for two frames (840,000 clocks, about 190 cells: seconds)
  and compare **every pin every clock** with the spec. Because T-a is a
  statement about *all* states, one frame from reset visits every legal state
  and the orbit closes (state at clock 420,000 equals state at clock 0, which is
  checked), the combination is: the netlist's transition and output functions
  equal the spec's everywhere (T-a, T-b), and the spec has the VGA run lengths
  (T-c). **The honest label of the whole timing contract is the weakest of its
  parts: `exhaustive` for T-a and T-b, `tested` for T-c and T-d, so the chain is
  reported `tested` until `hw-proof` can express "the spec orbit closes" as an
  invariant claim; then it becomes `checked`.** A `bounded(840000)` receipt is
  recorded for T-d as that claim's honest rung.
* **Sabotage:** hsync 95 clocks; polarity flipped; `h` wraps at 798 or 800;
  `v` wraps at 524; active window one clock too long. Each must fail T-a, T-b
  or T-d, and the counterexample replays.

### 7.6 The shader budget check

> **B1.** `rom_addr = h[3:0]`, `start = (h[3:0] == 0)`, `dload = (h[3:0] == 15)`
> and for every legal `h` (0..799): `next(h)[3:0] = (h[3:0] + 1) mod 16`.
> **B2.** The ROM image type holds at most `16` bytes and `GROUP_CLOCKS == 16 ==
> ROM_BYTES` as a compile-time assertion shared by the timing brick, the
> assembler and the validator.

B1 is a statement about 800 values, enumerated (rung `exhaustive`); it is true
because `800 = 50 x 16`. Sabotage: a counter that wraps at 799 *and* resets
the low nibble (slot 15 appears early on the next line) fails B1. B2 is a
constant assertion and a unit test on `ShaderImage::new`.

### 7.7 Reset

P8 as in the table: first form of the VER18 reset claim, listing every flop.
The deliberate choice that `moff` and `done` reset to 0 makes "all flops 0" the
reset image, so the claim is one line (`init = 0`) and the cell library needs
only `DFF_R`.

### 7.8 Evidence ids (proposals, following ING00 section 6.3)

`gate/ingotg1/truth-table/lane-alu`, `.../decoder`; `gate/ingotg1/drat/lane`,
`.../mask`, `.../noninterference`; `gate/ingotg1/step-equivalence/array` (P9);
`gate/ingotg1/structural/lane-wiring`, `.../budget`; `gate/ingotg1/reset/core`;
`gate/ingotg1/timing/next-state`, `.../decode`, `.../pins` (a new kind, pattern
`gate/*/timing/*`, needs an entry in `code/assumptions/evidence-kinds.json` as the
two new kinds of ING00 section 6.3 did); `gate/ingotg1/step-differential/lockstep`
(section 9). The chip token `ingotg1` is a proposal: confirm it against the
id grammar of ING00 section 6.1 before committing the catalogue.

---

## 8. Golden shaders

Six shaders. Each is given as source (assembly), bytes, and the colour as a
**closed-form function** of `(x, y, f)` so a reference image can be computed
*without running the ISA*. Conventions: `x = screen_col >> 2` (0..159),
`y = screen_row >> 1` (0..239), `f` the frame number mod 256; the colour value
`C` is 0..63, red = `C >> 4`, green = `(C >> 2) & 3`, blue = `C & 3`. ROM images
are padded with `0x00` to 16 bytes (or end in `END`, as below). Every one passes
define-before-use (2.5). The corpus lives at
`code/specs/data/ingotg1/golden/S1..S6.{asm,hex,expect.json}` (committed by the
golden slice, not by this spec).

| # | Name | Source | Bytes | `C(x, y, f)` |
|---|---|---|---|---|
| S1 | solid red | `LDI r0,3` ; `SWP r0` ; `OUT r0` ; `END` | `83 C3 E0 FF` | `48` (`0x30`, R=3 G=0 B=0), constant |
| S2 | x ramp | `RDS r0,X` ; `OUT r0` ; `END` | `D0 E0 FF` | `x mod 64` |
| S3 | checkerboard (2 x 2 shader-pixel tiles: 8 x 4 screen px) | `RDS r0,X` ; `RDS r1,Y` ; `XOR r0,r1` ; `LDI r2,2` ; `AND r0,r2` ; `LDI r3,0` ; `OUT r3` ; `CMPEQ r0,r2` ; `NOT r3` ; `OUT r3` ; `END` | `D0 D5 51 A2 32 B0 E3 62 CE E3 FF` | `63` if `((x XOR y) AND 2) != 0` else `0` |
| S4 | XOR pattern | `RDS r0,X` ; `RDS r1,Y` ; `XOR r0,r1` ; `OUT r0` ; `END` | `D0 D5 51 E0 FF` | `(x XOR y) AND 63` |
| S5 | animated moving ramp | `RDS r0,X` ; `RDS r1,F` ; `ADD r0,r1` ; `SHR r0` ; `SHR r0` ; `OUT r0` ; `END` | `D0 D6 11 C1 C1 E0 FF` | `((x + f) mod 256) >> 2` |
| S6 | split with a divergent boundary (the mask demo) | `RDS r0,X` ; `LDI r1,5` ; `SWP r1` ; `LDI r2,1` ; `OR r1,r2` ; `LDI r2,3` ; `SWP r2` ; `LDI r3,3` ; `CMPLT r0,r1` ; `OUT r2` ; `MNOT` ; `OUT r3` ; `END` | `D0 95 C7 A1 46 A3 CB B3 71 E2 E5 E3 FF` | `48` (red) if `x < 81` else `3` (blue) |

Checks on the table (done by hand here; the golden slice recomputes them):

* **S1.** `LDI r0,3 = 1000 0011 = 0x83`; `SWP r0 = 1100 0011 = 0xC3`; `0x03` then
  swap nibbles is `0x30 = 48`; `OUT r0 = 0xE0`; `END = 0xFF`.
* **S3.** After `XOR`/`AND`, `r0 = (x XOR y) AND 2`; `CMPEQ r0,r2` keeps lanes
  where `r0 == 2`; `NOT r3` turns `0` into `0xFF` only in those lanes; `OUT r3`
  writes `0xFF AND 63 = 63`. In a group (four consecutive `x`), bit 1 of `x`
  differs between lanes 0,1 and lanes 2,3: **this shader diverges inside every
  group**, which is what makes it the mask test.
* **S5.** `(x + f) mod 256` is at most 255, so `>> 2` is at most 63 and the low
  six bits are the whole value. The picture scrolls one shader pixel (four
  screen pixels) per frame.
* **S6.** `x < 81` splits group 20 (`x = 80..83`): lane 0 red, lanes 1-3 blue.
  The constant `0x51 = 81` is built as `0x50 OR 0x01`.
* Byte values were derived from section 2.2's encoding:
  `RDS r1,Y = 1101 01 01 = 0xD5`; `RDS r1,F = 0xD6`; `XOR r0,r1 = 0 101 00 01 =
  0x51`; `AND r0,r2 = 0 011 00 10 = 0x32`; `CMPEQ r0,r2 = 0 110 00 10 = 0x62`;
  `CMPLT r0,r1 = 0 111 00 01 = 0x71`; `OR r1,r2 = 0 100 01 10 = 0x46`;
  `ADD r0,r1 = 0x11`; `NOT r3 = 1100 11 10 = 0xCE`; `SWP r1 = 0xC7`,
  `SWP r2 = 0xCB`; `SHR r0 = 0xC1`; `LDI r2,2 = 0xA2`, `LDI r3,0 = 0xB0`,
  `LDI r1,5 = 0x95`, `LDI r2,1 = 0xA1`, `LDI r2,3 = 0xA3`, `LDI r3,3 = 0xB3`;
  `OUT r2 = 0xE2`, `OUT r3 = 0xE3`; `MNOT = 0xE5`.

**The reference image.** For frame `f`, the pixel at screen column `px` and
row `py` is `C(px >> 2, py >> 1, f)` mapped to 8-bit channels
(`channel * 85`), written as PPM P6. It is computed by hand-written closed-form
Rust (a `match` on the shader id, one expression each, **not** a call into the
ISA model), so it is an independent oracle for the ISA model and the netlist.

---

## 9. Lock-step and simulation plan

```text
   golden S1..S6 (.asm / bytes / closed-form C(x,y,f))
        |
        +--> assembler + validator  (budget <= 16, define-before-use, reserved bytes flagged)
        |
        +--> (a) closed-form reference  C(x,y,f)               independent hand-written integer code
        +--> (b) ingotg1-isa, concrete BvDomain (lanes as Bits vectors, 64 patterns/call)
        +--> (c) ingotg1-netlist on hardware-vm::hnl  (the HNL netlist, cycle-accurate)
        +--> (d) a second, plain-u8 byte-at-a-time interpreter  (no BvDomain; a different style)
             |
             lock-step per group:  compare (r0..r3, moff, c, d) per lane per clock for (b), (c), (d)
             per pixel:            compare the colour from (a), (b), (c), (d)
             per frame:            ingotg1-render drives the whole top netlist for 420,000 clocks,
                                   captures the 8 uo_out pins each clock, reconstructs the visible
                                   image from the sync pulses, compares with (a)'s reference image
             waveform:             vcd-writer dumps pins + h, v, f, t, byte for one scanline group
```

* **The ISA model** `code/packages/rust/ingotg1-isa`: `lane_step` written once
  against `hw_proof::BvDomain` (as `ingot4-isa` does), a vector wrapper that
  applies it to four lanes, and the validator. Concrete mode runs 64 states per
  call; symbolic mode builds the AIG for P3-P5. A concrete-only unit test checks
  every instruction row of section 2.3 for every `(a, b)` at 8 bits.
* **The netlist** `code/packages/rust/ingotg1-netlist`: `build_lane`,
  `build_array`, `build_timing` (the `vga-timing` brick lives in a kit crate;
  the chip crate only wires it), `build_top(lanes, w)` for `lanes in {2, 4}`,
  `w in {4, 8}`. A harness `TopGpu` mirrors `ingot4-netlist`'s `TopCpu`: feed
  `rom_data` from a 16-byte image, tick the clock, read pins. **A word on
  "lanes":** `hardware-vm::hnl` already has *simulator lanes* (the 64 bit-parallel
  copies of a design, `HnlSimulatorG<u64>`); those are unrelated to the GPU's four
  lanes. The spec and the code name them "simulator lanes" and "GPU lanes". They can
  be used together: 64 *independent frames or scanlines* (each with its own `f`)
  can be simulated at once by loading counter state per simulator lane, which is
  how a whole-frame render stays fast.
* **Lock-step.** `cpu-lockstep`'s `Oracle` trait and `ArchState` are
  Ingot-4-shaped (`REGISTER_COUNT = 16`, `acc`, `stack`), so slice S7 either
  generalises the crate to an associated state type (a change to a kit crate,
  needing its own tests and CHANGELOG) or writes a G1-local harness with the same
  first-divergence report and mutation-test hook. The decision is part of S7, and
  the lesson from Ingot-4 applies: **a lock-step that reads only flop state never
  sees faults in output pins, gating or reset** (`lessons.d/a-lock-step-that-reads-only-flip-flop-state-never-sees-faults.md`),
  so the adapter must also compare the **pins** every clock, run a "dirty"
  netlist (random initial register contents, since registers are not cleared per
  group) and run past `END`.
* **There is no historical oracle** for an original design (Ingot-4 had two 4004
  simulators). Independence comes from (a) the closed form, (d) a differently
  written interpreter, and the Verilator / Yosys votes of the Verilog slice (the
  same external votes ING00 section 4.1 plans for Ingot-4).
* **The frame renderer** `code/programs/rust/ingotg1-render`: drives the top
  netlist for `N` frames, samples `uo_out` each clock, **recovers the image
  from the pins** (find the vsync pulse, then each hsync pulse, then the active
  window by the porches of 4.1), and writes PPM (and PNG if a PNG writer exists
  in the repo; PPM needs none). The comparison against the closed-form image is
  pixel-exact for each golden shader at frames `f = 0, 1, 255, 256` (to see the
  wrap). A capability declaration limits the program to writing under its
  output directory (ING00 section 9.3(b)). It also writes a VCD of one group
  (about 20 clocks around slot 0, and around the hsync pulse) via `vcd-writer`.
* **Cost.** One frame is 420,000 clocks of a ~2,000-cell netlist: about 0.8
  billion cell evaluations scalar, tens of seconds in `--release` (the same
  lesson: run the heavy suites in release, keep hostile tests in debug).

---

## 10. Slice plan

One PR per slice, in dependency order. Sizes are rough (S = under 300 lines,
M = 300-1,000, L = more). **H** = mechanical, suitable for a fast model once the
spec is fixed; **D** = design-heavy, wants a stronger model or a human review of
the design. All slices are **Rust only**; no slice touches the frozen Python
`hardware-vm` HNL simulator or `nibble4-netlist`.

| # | Slice | Acceptance criteria | Size | Kind |
|---|---|---|---|---|
| S0 | **This spec** (GPU00) + the ING00 pointer | merged; owner has answered O1-O3 or accepted the defaults | S | done |
| S1 | `vga-timing` brick: `build_timing(params)` (counters, sync/active decode, strobes) with the contract of 7.5; its spec model (`BvDomain` and plain integer), README with the timing diagram, CHANGELOG | netlist validates and flattens; T-a, T-b exhaustive over 2^20; T-d two-frame pin check; sabotage set rejected; gates G1-G3 | M | D (the stored-coordinate offsets) |
| S2 | Mask unit brick `ig1_mask` (forcing at slot 0, `CMP`/`MSET`/`MNOT`, write-enable gating) | exhaustive over its small input space; sabotage (replace-not-AND, raw-`m` for `MNOT`) | S | H |
| S3 | `ingotg1-isa`: `lane_step` on `BvDomain`, vector wrapper, assembler, validator, `ShaderImage`, the closed-form reference (a) and the plain interpreter (d) | every row of 2.3 unit-tested at 8 bits; goldens assemble to the bytes of section 8; validator rejects the sabotage shaders; >95% line and branch | M | D (the ISA is the contract) |
| S4 | Lane datapath, `ig1_lane`, width and lane-count parameterised: regfile via `datapath::regfile`, ALU, `RDS` mux, compare, `c`/`d`, mask | lane netlist simulates equal to `lane_step` on random state (64 per call); P1 ALU exhaustive; counts recorded in the README | L | D (the ALU) |
| S5 | Shader decode + `done` + shared control: `ig1_decoder` generated from the ISA table | P2 exhaustive over 512; every byte decodes; reserved bytes `NOP` | M | H once the table is data |
| S6 | `build_top(lanes, w)` + `TopGpu` harness: timing, decoder, lanes, display mux, output registers; pin map of section 5 | simulates S1..S6 to the right colours at `(x, y)` samples; counts `stat`-style table in the README (cells, flops); reset check | L | D |
| S7 | Lock-step: either generalise `cpu-lockstep` or a G1 harness; pin comparison; dirty-state and past-`END` runs; mutation hook | (b) = (c) = (d) = (a) on all goldens at several `f`; mutation sweep kills at least 99% | M | D (the harness shape) |
| S8 | `ingotg1-proofs` program: P1-P4, P8, P10 with sabotage, receipts and `evidence/hw-claims.json` | receipts regenerate byte-identically; `check` re-verifies; every control SAT with replay | L | D (specs, sabotage choice) |
| S9 | Non-interference P5 (structural + 12 miters) and budget P7, timing P6 wired into the proofs program | the 12 miters UNSAT with DRAT accepted; sabotage cross-wire SAT; B1 enumerated | M | D |
| S10 | `ingotg1-render` frame renderer + reference images + VCD | pixel-exact against the closed-form image for S1..S6 at the listed frames; writes PPM; capability-limited | M | H |
| S11 | Warrant vector machine + `refines` (needs #20811) and P9 | the Warrant machine and the Rust `BvDomain` model proved equal by one miter; refinement `checked`; **or** P9 recorded `pending` if #20811 has not landed | L | D |
| S12 | Verilog (`hnl-verilog`) + Verilator lint + Yosys `stat` and equivalence | the Yosys cell count replaces section 6; decision on G1 vs G1-2L **recorded** | M | H (the tools exist) |
| S13 | Tiny Tapeout package `tt_um_ingot_g1` (info.yaml, docs, tests replaying S1..S6 through the pin map), after #21022 settles the test-bench choice | passes the template lint/test/harden CI; submission and payment remain owner actions | M | H |

Dependencies: S1, S2, S3 are independent and can run in parallel; S4 needs S3
(the model) and S2; S5 needs S3; S6 needs S1, S4, S5; S7 and S10 need S6 and S3;
S8 and S9 need S4, S5, S6; S12 needs S6; S13 needs S12 and #21022. The
quality gates of ING00 section 9 apply to every slice, and a gate not met is
recorded **pending** in the crate README and the issue, never skipped.

---

## 11. Open questions for the owner

None of these is decided by this spec; each states what the spec assumes if the
owner does not answer.

| # | Question | Default assumed |
|---|---|---|
| **O1** | **How much area is the owner prepared to buy?** A 1x1 tile or 1x2? G1 is estimated at ~1,900 cells (probably two tiles) and G1-2L at ~1,100 (probably one). Is the trigger in section 1.3 ("build the 2-lane instance if Yosys exceeds the budget") acceptable? | Build G1; fall back to G1-2L on a Yosys result above the owner's budget |
| **O2** | **4-bit or 8-bit lanes?** Should G0 (4-bit lanes, citing the existing Ingot-4 ALU receipts) be built as a product, or only as a test instance? | 8-bit is the product; 4-bit is a test configuration |
| **O3** | **Colour depth and PMOD.** Is the target board the "Tiny VGA" PMOD (2 bits per channel, 6-bit colour) with the pin order of section 5, or another? The order in section 5 is from memory, not from this repository. | 6-bit colour, Tiny VGA order, to be verified |
| **O4** | **Pixel clock and monitor.** Is 25.175 MHz (59.94 Hz) or 25.200 MHz (60.00 Hz) the board's clock, and has the owner a monitor to test? The tolerance quoted is the standard's, not a measurement. | 25.175 MHz nominal |
| **O5** | **ROM scheme.** Does the board's ROM (a microcontroller or memory) answer within one 40 ns clock including pad delays? If not, accept the registered-instruction option (+8 flops, about +25 cells, group shifted by one clock), or a once-per-frame on-chip shader store (+260 cells)? | Same-clock ROM, as Ingot-4 |
| **O6** | **vsync alignment.** Accept the documented 16-clock lead of the vsync edges (free), or pay about 30 cells for canonical alignment? | Accept the lead |
| **O7** | **Naming and trademark.** The family name "Ingot" has had **no trademark search** (ING00 section 1 item 4); "GPU" in a product title and the chip name `Ingot-G1` should be cleared before any public page, `info.yaml` or tape-out metadata uses them. | Owner action before S13 |
| **O8** | **Per-group register clear.** Spend about 128 cells to clear registers at slot 0 (removing the define-before-use rule of 2.5), or keep the rule? | Keep the rule |
| **O9** | **Frame `f` and `hold`.** Is a still-image `hold` pin wanted, or should that pin be given to another debug signal? | `hold` on `uio[6]` |
| **O10** | **Next step on the GPU branch.** ING00 names an SIMT compute core with external RAM ("Ingot-G2") next. Should G2 reuse G1's lane module unchanged (it can, via `lanes` and `W`), or is a different lane designed? | Reuse |

---

## 12. Non-goals and honest scope

* Not a rasteriser, not a general GPU: no triangles, no memory, no texture.
* No claim about analog VGA signal quality (levels, rise time, the DAC or
  resistor ladder on the PMOD): those are off-chip.
* No timing closure, power, DRC or LVS claims (ING00 section 8); the 25.175 MHz
  target is a design intent until the external flow reports.
* Hardware evidence stays at `checked` at most; "proved" is never used.
* The cell, flop and area numbers are **estimates**; the first measured figure
  is the Yosys `stat` of S12, and this document is updated with it.
* The nothing-new-in-Python rule holds: the Python `hardware-vm` HNL simulator
  and `nibble4-netlist` are untouched and nothing here depends on them.
