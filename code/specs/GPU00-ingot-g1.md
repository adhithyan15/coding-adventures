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
`hnl-verilog`, `vcd-writer`) plus one **kit brick** (the `vga-timing` generator, owned by ING05) and a small
chip-local mask unit (`ig1_mask`).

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
avoid memory: a 640x480 frame at 6 bits per pixel is 1,843,200 bits (even a 160x240
shader-pixel image at 6 bits is 230,400), orders of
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
| Cells, whole chip (est.) | **~1,750** (1,930 with Ingot-4-style glue) | ~1,040 (1,140 with glue) | ~1,250 (1,380 with glue) | ~810 (890 with glue) |
| Flip-flops (est.) | ~229 | ~139 | ~169 | ~109 |
| Golden shaders expressible (section 8: 6 shaders) | 6 of 6 | 6 of 6 (coarser) | 3 of 6 (no checkerboard, XOR pattern or `x < 81` compare) | 3 of 6 |
| Proof reuse | ALU, regfile, decoder re-checked at new widths (cheap: ALU is 2^20 inputs, exhaustive) | same | **receipts for `ingot4_alu` and `acc_cy` cited at their exact parameters** | same |

How to read the table:

* **The fixed cost dominates.** About 330 cells (the VGA counters and sync
  decode, the shared decoder, the colour mux and output registers, the frame
  counter) are paid whatever the lane count, so halving the lanes saves about
  *41%* of G1's cells (716 of 1,753), not 50%, and halving the lane width (8 to
  4 bits) saves about 29%.
* **G0's proof reuse is real but small.** G0 can cite the existing
  `ingot4-proofs` receipts for `ingot4_alu` (`gate/ingot4/alu/miter` and
  `.../exhaustive`) and the accumulator block at *exactly* the parameters they
  were checked at (ING01 section 4.3: a brick claim at width W is not a claim at
  2W). But the saving is a few seconds of proof time per block; the 8-bit ALU is
  2^20 inputs, comfortably inside the `enum_bits` limit of `hw-proof` (2^30
  patterns), so G1 checks its own ALU exhaustively too.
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
explicit trigger: if the Yosys `stat` (taken early, slice G1-07) exceeds the area
the owner is prepared to buy (open question O1), build the 2-lane instance instead
of redesigning. The 4-bit instance is kept only as a fast test configuration
and as a way to cite Ingot-4 receipts (open question O2 asks the owner whether
G0 should be built as a product anyway). The recommendation is not silent: the
numbers are the table above, and section 11 lists the owner decisions that can
overturn it.

One honest caveat: **the issue text estimates 1,000-1,500 cells for G1; this
spec estimates ~1,750-1,930.** The difference is almost entirely the four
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
* **Which operands are reads.** `MOV` reads only `rs`; `LDI` and `RDS` read no
  register; `SHL`/`SHR`/`NOT`/`SWP` read `rd`; the other two-register ops and
  `CMPEQ`/`CMPLT` read `rd` and `rs`; `OUT` reads `rs`. This matters for the
  validity rule of section 2.5.
* **Floating ROM pins.** Pull-ups on the `rom_data` pins are recommended: an
  undriven bus then reads `0xFF` = `END`, which freezes the lanes, whereas
  pull-downs read `0x00` = a no-op; either is safe and defined.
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

Registers and the colour register are reset only by `rst`, **not cleared per
group** (clearing 128+ bits per chip would cost about 128 cells; section 6). So
an unwritten resource holds whatever the lane computed on the *previous* group.
To keep a colour a pure function of `(x, y, frame)` a shader must obey a rule
that covers **every per-lane resource: `r0..r3` and the colour register `c`**:

> **Define-before-use.** A resource is *defined* at a program point if it was
> written under the **full mask** (every lane active: since slot 0 or since the
> last `MSET`, with no `CMP` since), **or** it was written under some mask `M`
> and again under `MNOT` of that same `M`, with no `CMP` or `MSET` in between.
> A resource may be **read** only when defined, and **`c` must be defined by
> `END` or by slot 15** (whichever executes last).

Why the second clause is sound at any nesting depth: `MNOT` is an *exact
complement* of `m_eff` (section 2.4), so the writes under `M` and under `NOT M`
together reach every lane. (What `M` itself is, after how many `CMP`s, does not
matter.) The validator tracks the mask as an identity-and-polarity pair: a `CMP`
creates a fresh identity, `MNOT` flips the polarity, `MSET` and slot 0 reset it
to "full".

Details the validator applies: bytes after `END` are ignored; the padding byte
`0x00` (`MOV r0,r0`) is exempt (it is a no-op, so reading `r0` there is not a
violation); `MOV` reads only `rs`, and `LDI`/`RDS` read nothing (section 2.3).

*Counterexample the rule rejects:* `RDS r0,X; LDI r1,8; CMPLT r0,r1; OUT r0;
END`. For `x >= 8` the `OUT` is masked off and the lane shows the **previous
group's** colour, so the image is not a function of `(x, y, f)`; `c` is not
defined at `END`, and the validator refuses it.

*Why S6 is pure:* `r0..r3` are all written under the full mask before the
`CMPLT` (so every read after it is of a defined register), and `c` is written by
`OUT r2` under `M` and by `OUT r3` under `MNOT` of the same `M` (no `CMP` or
`MSET` between), so `c` is defined at `END`. S3 defines `c` by an `OUT` under the
full mask before its `CMPEQ`. The hardware behaviour for a violating shader is
still defined (the stale value is read), only not *useful*.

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
  |  + done flop    |      mset, mnot  (all state-changing lines AND go)           |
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
              +-- write enable = we AND m_eff AND go                              |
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

### 3.2a The lane ALU interface (as built in G1-04)

`ig1_lane_alu` takes `a`, `b` (`W` bits) and a 4-bit op code `op`, and returns `result`
(`W` bits) and the flags `eq`, `lt`, `cond`. The lane builds `op` from the raw instruction
byte, `op = {h_unary, ir[6], h_unary ? ir[1] : ir[5], h_unary ? ir[0] : ir[4]}`, so no decode
is needed:

| op | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8..11 | 12 | 13 | 14 | 15 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| result | `b` | `a+b` | `a-b` | `a&b` | `a\|b` | `a^b` | `a-b` | `a-b` | = 12..15 | `a<<1` | `a>>1` | `~a` | swap halves |

* The lane emits 0..7 for two-register instructions and 12 + `kk` for the unary ones
  (`1100 dd kk`); codes 8..11 are defined (same operations as 12..15) but **unreachable from
  the lane**.
* For the compare ops 6 and 7 the ALU's `result` is `a - b`; this is not an ISA result (the
  lane never writes it) but part of the ALU's own contract.
* Flag validity: `eq` is valid for every op; `lt` is valid when `op[1] = 1` (the adder is in
  subtract mode); `cond = op[0] ? lt : eq` is valid for ops 6 and 7 only.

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
* What *is* reused from Ingot-4 is the **external-ROM port idea** (PF46 section
  7.2, PF46d section 8): the ROM is outside the netlist, the core drives an
  address from flops and its only data-dependent input from the ROM is the byte
  pins. It is **not** the same-clock contract: G1 registers the byte (below).
  The id is **`gate.memory.external-rom-registered-1clk`** (a proposal; the
  Ingot-4 id `gate.memory.external-rom-combinational` of ING00 section 6.2 does
  not apply): the core samples `rom_data` on every rising edge into an 8-bit
  instruction register `ir` (`DFF_R`, reset to `0x00` = a no-op) and executes
  `ir` on the next clock. The external source therefore has **a full clock
  period** to answer, and may ignore the address altogether and stream 16 bytes
  cyclically, synchronised by `grp` (as an RP2040 PIO program would).
* **Presenting the address one clock early (default, 0 cells).** The byte
  executed in slot `t` must be on the pins during clock `t-1`. Default: the pins
  carry `rom_addr = t`, and the **assembler rotates the ROM image by one** so
  that address `a` holds the byte of slot `(a+1) mod 16`. The alternative
  (`rom_addr = (t+1) mod 16`, a 4-bit modular incrementer, about 4-7 cells, image
  stored naturally) is kept for boards that want an unrotated image. **No timing
  constant, strobe or display window changes either way** (a one-clock shift of
  the *group* would break `RDS X` in slot 15, because `g = h[9:4]` changes in the
  middle of it; this design shifts only the byte, not the group). After reset
  `ir = 0x00`, so slot 0 of the very first group executes a no-op. On the brick
  path (4.6) that is one of **two** visible effects, once: group 0 of line 0 also
  has no pre-roll (see "The start-up exception" at the end of 4.6).
* The decoder is a new module built with the *recipe* of `ingot4-netlist`'s
  decoder (AND/OR/NOT networks over the byte; every output gated by "running"),
  with the gating signal `go = NOT done_eff` in place of `NOT halted`. It is
  not gated on the raw `done` flop: `END` is forgotten at slot 0 (section 2.4),
  so gating on the raw flop would freeze slot 0 of every group after an `END`.
  It is generated
  from the ISA table of section 2.3 (ING01 section 4.4 `isa-table`; G1 is its
  first chip whose table starts as data).

### 3.4 Where each block comes from

"As is" means the existing function is called with no change. "Param" means
an existing, width-generic function is called with new parameters. "New" means
code that does not exist. Paths are on `main`. (The `datapath::*` functions moved out of `hnl-builder`: the combinational ones (adders, `is_zero`, `equal`, `equals_const`, `mux_tree`, decoders) are in the `hnl-bricks-comb` crate and the sequential ones (`register`, `regfile`, `up_counter`) in `hnl-bricks-mem`.)

| Block | Cells (est.) | Source | Class |
|---|---:|---|---|
| Ripple adder `W = 8` (inside lane ALU) | 40 | `hnl_bricks_comb::ripple_adder` (`code/packages/rust/hnl-bricks-comb/src/arith.rs`; 5W cells) | Param |
| Subtractor conditioning (invert `b`, carry-in) | 12 | `hnl_bricks_comb::subtractor` recipe (6W + 2) | Param |
| Equality / zero-detect for `CMPEQ` | 8 | `hnl_bricks_comb::is_zero`, `hnl_bricks_comb::equal` | As is |
| Result mux per bit | 80 | `hnl_bricks_comb::mux_tree` (`select.rs`; (N-1)W `MUX2`) | Param |
| Lane register file `4 x 8`, 2 read, 1 write | 118 (32 flops) | `hnl_bricks_mem::regfile` (`code/packages/rust/hnl-bricks-mem/src/seq.rs`; builder is parametric in regs, width, ports; **not** `ingot4_netlist::regfile`, whose `REGFILE_CFG` is fixed at 16 x 4) | Param |
| Lane ALU module `ig1_lane_alu` | ~164 | recipe of `ingot4-netlist/src/alu.rs` (one shared adder with operand conditioning; the G1 lane ALU takes a 4-bit op-code operand built from `ir`, not one-hot op lines, see section 3.2a), but that module is hard-wired to `NIBBLE = 4` and has no logic ops, so it **cannot** be reused at 8 bits | New (recipe reused) |
| `RDS` mux (X, Y, F, LANE) | ~24 | `hnl_bricks_comb::mux_tree` | Param |
| `register` with write enable (`c`, `d`, `moff`) | 2 cells per bit | `hnl_bricks_mem::register` | As is |
| `h`, `v`, `f` counters | 59 / 60 / 32 | `hnl_bricks_mem::up_counter` (4W cells; load = wrap) | Param |
| Constant compares for the sync/active decode | ~60 | `hnl_bricks_comb::equals_const` and comparisons | Param |
| Output registers (8 `DFF_R`) | 8 | `NetlistBuilder::dff_r_bus_into` | As is |
| **`vga-timing` brick** (counters, hsync, vsync, active, `line_end`, `frame_end`; canonical 640x480@60 coordinates, total next-state) | ~190 | **ING05 kit brick** (slice B14, moved early); its proofs are brick proofs, cited by the chip through `bricks.lock` | Kit brick (cited) |
| **Lead glue** (`ig1_lead`): `rom_addr`, `start`, `dload`, `g`, `y`, `f`/`hold`, the 16-clock lead, `grp`/`frm` | ~55 (section 4.6) | chip-local in `ingotg1-netlist` | New, chip-local |
| **Mask unit** `ig1_mask` (`moff`, forcing at slot 0, `CMP`/`MSET`/`MNOT`, write-enable gating) | ~10 per lane | chip-local (ING05 drops `mask-unit` from its v1 brick list) | New, chip-local |
| Shared decoder `ig1_decoder` | ~70 | recipe of `ingot4-netlist/src/decoder.rs` (78 cells for 21 opcodes) | New (recipe reused) |
| ROM validator, shader assembler | n/a | Rust tool, section 9 | New |
| `hnl-flat`, `hnl-aig`, `hw-proof`, `drat-check`, `bit-blaster`, `hnl-verilog`, `hardware-vm::hnl`, `vcd-writer` | n/a | kit crates, used unchanged | As is |
| `cpu-lockstep` | n/a | its `Oracle` trait and `ArchState` are Ingot-4-shaped (`REGISTER_COUNT = 16`, `acc`, `stack`): **G1 uses a G1-local per-clock 4-lane harness** (slice G1-08); generalising `cpu-lockstep` is deferred to Ingot-8 | Param (design call) |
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
| instruction register `ir` (section 3.3) | 8 | `0x00` (no-op) |
| output registers: 6 colour + `hs` + `vs`, **stored active-high** (a 0 is "inactive"); the pins are `hsync_n = NOT hs`, `vsync_n = NOT vs` (2 inverters after the flops) | 8 | 0 (pins high) |
| `grp`, `frm` (registered strobes for the pins) | 2 | 0 |
| `hold` synchroniser (2 flops) | 2 | 0 |
| **Total** | **229** | |

(Ingot-4 at `W = 8`: 113. G1 is about 2.0x in state, 2.2x in cells.) **Reset**
is Ingot-4's convention (PF46d section 7): asynchronous, active high inside,
all flops, the wrapper inverts `rst_n`. After reset, `h = v = f = 0` and the
first slot executes on the first clock. At reset the pins read colour 0 and **both syncs high (inactive)**, because the
flops hold the active-high `hs`/`vs`; the pins are not pulses a monitor can
lock to; the first visible frame is the first complete
frame after reset (section 4.5).

### 3.6 Critical path (to be measured, not claimed)

Because the instruction byte is registered, the longest on-chip path is
`ir` flop -> decoder -> regfile read mux -> 8-bit ripple adder -> result mux ->
regfile write-enable mux -> flop: roughly 30 gate levels, a few nanoseconds
against a period of 39.7 ns at 25.175 MHz. The *external* path (`rom_addr` pads
-> ROM -> `rom_data` pads -> `ir`) now has the whole period, instead of a share
of it. **The pad-delay and external-ROM access figures are unverified**; they
are to be checked against the Tiny Tapeout documentation and the board. PF46
section 7.2 judged the same-clock round trip "trivially true at the slow clocks
(kHz to low MHz) a demo board supports"; at 25 MHz that is not trivial, which is
why G1 does not inherit it: the registered byte costs 8 flops (and 0 cells with
the rotated-image default).

### 3.7 Brick and block names (one place)

Names used in this spec for the shared blocks, in one table so that a later
reconciliation with the ING04/ING05 naming is a one-place edit:

| Role | Name in this spec | Module / crate |
|---|---|---|
| timing generator (`clk rst -> h v hsync vsync active line_end frame_end`) | `vga-timing` | ING05 kit brick (canonical coordinates; cited via `bricks.lock`) |
| G1 timing glue (lead, strobes, `g`, `y`, `f`) | `lead-glue` | `ig1_lead`, chip-local |
| external ROM port (registered byte, address one early) | `rom-port` | `ig1_rom_port` |
| lane register file (4 x 8, 2R1W) | `lane-regfile` | `hnl_bricks_mem::regfile` instance (kit name unchanged; adders keep their kit names too) |
| lane ALU | `lane-alu` | `ig1_lane_alu` |
| mask unit | `ig1-mask` | `ig1_mask`, chip-local (not a kit brick) |
| shader decoder | `shader-decoder` | `ig1_decoder` |
| lane | `lane` | `ig1_lane` |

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
  start), so the **vsync edges lead the canonical position by 16 clocks**:
  vsync changes 128 clocks after the hsync leading edge (canonical `h' = 784`
  against `656`), where 144 is the common figure. Monitors lock on the pulse
  width and rate and do not care; this is accepted (O6, recorded default). An
  exact alignment would cost about 30 more cells.

### 4.2a Stored-coordinate view versus the generic brick (see 4.6)

Sections 4.2 and 4.4 derive the pipeline in *stored* coordinates (`h = h' + 16`)
because that makes every constant one compare. The `vga-timing` brick is generic
and counts in **canonical** coordinates; section 4.6 says how G1 realises the
same pipeline on it. The two views are equivalent; the stored view is the
derivation, 4.6 is the build.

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
   next f   = (h >= 799 AND v >= 524 AND NOT hold_s) ? f + 1 : f     (hold_s = synchronised hold)
   done_eff = done AND NOT start                  (mirrors m_eff: END is forgotten at slot 0)
   next done = ( byte == END ) OR done_eff        (the byte on `ir`, section 3.3)
   grp <= ( t == 15 )          frm <= ( h == 799 AND v == 524 )     (registered strobes, high in slot 0 / at h = v = 0)
```

`hs` and `vs` are stored **active-high** (`hs = 672 <= h < 768`) and the pins
are `hsync_n = NOT hs`, `vsync_n = NOT vs`, so the reset image (all flops 0)
puts both sync pins **high**. `done_eff` is why `END` ends only the current
group: at slot 0 the lanes run again even though `done` is still 1 from the
previous group, and if the slot-0 byte is itself `END` the flop is set again.

Blanking: during `NOT active` the colour pins are held at 0 (black), as a
monitor requires. The visible area is exactly `640 x 480` screen pixels.

### 4.5 Reset and the first frame

After reset `h = v = f = 0` and `hs = vs = 0`, so the sync pins read **high
(inactive)** (the flops store active-high sync, section 3.5). The first frame drawn is `f = 0`. A monitor
needs a few frames to lock, so the first visible frame is not special; no
"valid" pin is provided. (On the brick path the first 32 screen pixels of line 0
of the first frame are an exception: see "The start-up exception" at the end of 4.6.)

### 4.6 Realisation on the generic `vga-timing` brick

The brick (ING05, slice B14) has the interface `clk rst -> h v hsync vsync
active line_end frame_end` in canonical coordinates `(h', v')` with a total
next-state (any state returns to the legal orbit). Everything G1-specific is
chip-local glue, `ig1_lead`, in `ingotg1-netlist`:

```text
   t        = h'[3:0]                      (16 = 0 mod 16, so the slot number needs no offset)
   rom_addr = t  (rotated image)  or  (t+1) mod 16
   start    = ( t == 0 )          dload = ( t == 15 )
   g        = (h' + 16) >> 4  mod 50       lead: the group COMPUTED now is the one DISPLAYED next
   y_comp   = ((h' >= 784) ? (v' + 1) mod 525 : v') >> 1       (the next line's y during the pre-roll)
   f        increments 16 clocks before frame_end (decode of (h' = 783, v' = 524)), unless hold_s
   colour   = d[h'[3:2]] gated by the brick's `active`;  hs, vs from the brick's hsync, vsync
   grp      = registered (t == 15)                   high during slot 0
   frm      = registered (h' = 783 AND v' = 524)     high at (h', v') = (784, 524) = stored h = v = 0
              (the same decode as the f increment, but without the hold term)
```

* The display side is the brick's canonical `active`, `hsync`, `vsync`: **the
  vsync lead of section 4.2 disappears** (sync is canonical; O6 is moot on this
  path).
* The glue was estimated at about **+55 cells** over section 6.3 (a 6-bit
  modular incrementer for `g`, a 9-bit incrementer and mux for `y_comp`, and the
  `f` decode), about 1,990 cells with it. **Measured in G1-06 (netlist cells,
  before Yosys): `ig1_lead` is 128 cells (114 combinational, 12 flops, 2 constant)** at (4 lanes, W = 8): the `g`
  incrementer and wrap, four `x` buses (24 gather `BUF`s), the `y` incrementer and
  the `v = 524` compare, the `h = 783` compare, the `f` counter, `grp`, `frm` and the
  `hold` synchroniser; the brick is 139 cells and 20 flops; and the whole chip is
  **1,846 cells and 229 flops**, a little under the estimate. Section 6.4's table is the
  stored-coordinate estimate; Yosys (G1-07) replaces both.
* **G1-09 note (divergence, `ingotg1-proofs`).** The formulas above for `g` and
  `y_comp` are stated on the *reachable* counters (`h' < 800`, `v' < 525`). The
  netlist is a total function: above those bounds it computes `g = (h'[9:4] + 1)
  mod 64`, takes the pre-roll branch only for `h'` in 784..799, and increments
  `v'` without the `mod 525` wrap. P6b is an enumeration over **all** 2^20
  `(h', v')` (`domain: full`), so its specification (`lead_spec.rs`) states that
  total function; it equals the formulas above on every reachable pair
  (`tests/specs.rs` checks all 800 x 525). The brick's next-state is total too
  (7.5): an unreachable `h` goes to 0 in one clock, and an unreachable `v`
  (`v >= 525`) wraps to 0 at the **next line end** (the brick compares with `>=`,
  not `==`), so it may be seen by the glue for up to one line; no reachable
  behaviour of the chip depends on the extension. The flattened netlists measure
  **114 combinational cells plus 12 flops plus 2 constant cells = 128** for
  `ig1_lead`, and **1,607 combinational cells plus 229 flops plus 10 constant
  cells = 1,846** for the whole chip: the 128 and 1,846 above are flat counts
  that include flops and constants, and agree with the flattened measurement
  (1,607 is the combinational part alone). Of the 1,607 combinational cells, 8
  are dead (their outputs are read by nothing): the six `h_mov` .. `h_xor`
  decoder `AND4`s and two carry-out `AND2`s of the brick; a follow-up removes
  them.
* The brick has no knowledge of shaders: the constants 16, 784, 783 and 524 are
  glue parameters. The `grp` and `frm` strobes and the `hs`/`vs` active-high
  storage of section 3.5 apply to the pins after the brick.

On the brick path (4.6) the very first line has no pre-roll, so after reset group 0 of line 0
shows its reset display value (black) and group 1 runs slot 0 as the reset no-op `ir = 0x00`
(3.3): the left 32 screen pixels of line 0 of the first frame are not the shader's colour. Every
later line and frame is complete (G1-06 measured this).

**Accepted, and how a proof excludes it (decision Q3).** There is no pre-roll after
reset and none is added: it would need a non-zero reset value or a reset sequencer, which
breaks the all-`DFF_R`, all-zero reset image of 7.7 (and costs cells). The exception is
exactly the first 32 clocks after reset release (canonical cycles 0..31 of the first
frame): P8 is unaffected, and the timing check T-d and the renderer (G1-09, G1-10, G1-11)
must exclude **exactly those 32 clocks** of colour (not of sync) and no others.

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
 uio[3:0]      OUT   rom_addr = h[3:0] with a rotated ROM image (default), or (h[3:0]+1) mod 16 (section 3.3)
 uio[4]        OUT   grp: registered; high during slot 0 (group start; lets a streaming ROM resynchronise)
 uio[5]        OUT   frm: registered; high for one clock at h = v = 0, once per frame, **whether or not hold is high**
 uio[6]        IN    hold: while high (after a 2-flop synchroniser) the frame counter does not advance (a still image)
 uio[7]        IN    reserved; tie low
 uio_oe        = 0011_1111     (bits 5:0 outputs)
 clk           IN    pixel clock, 25.175 MHz nominal
 rst_n         IN    active-low reset (the wrapper inverts it to the core's `rst`)
 ena           IN    unused
```

* **The VGA output order** (two bits per channel, sync wires sharing the byte)
  is taken from two public sources: the `mole99/tiny-vga` README on GitHub (Pmod
  pins 1-4 are R1 G1 B1 VS, pins 7-10 are R0 G0 B0 HS, VCC 3V3) and the
  `TinyTapeout/vga-playground` example `src/examples/stripes/project.v`
  (`uo_out = {hsync, B[0], G[0], R[0], vsync, B[1], G[1], R[1]}`). Both agree
  with the map above. The owner confirms they own the PMOD (O3). The core is
  unaffected: the wrapper is a renaming layer and the
  core exposes `{r[1:0], g[1:0], b[1:0], hsync_n, vsync_n}`.
* **Why 6-bit colour.** It is what the PMOD can display: 2 bits per channel,
  64 colours. `OUT` keeps the low six bits of a register, so a lane's byte is
  `xxRRGGBB`.
* **How the shader reaches the chip.** The ROM is read **every clock**, a byte
  for each of the 16 slots of every group, i.e. continuously, not once per
  frame. This is the Ingot-4 external-ROM *port* (PF46 section 7.2 option B: a
  ROM outside the chip, chosen there so any program can run), with the byte
  **registered** on the way in (section 3.3), so the source has a full period. A microcontroller
  or a 16-byte memory can act as the ROM. A *once-per-frame load into an on-chip
  shader store* would need 128 more flops plus load logic (about 260 cells) and a
  load protocol on the pins; it is rejected for G1 and only worth revisiting if
  the board's ROM device cannot supply a byte per clock (O5). A *hard-wired on-chip shader* is the
  PF46 Option A shape (about 60-100 cells for 16 bytes) and cannot run a
  different shader after tape-out; rejected for the same reason PF46 rejected it.
* `grp` and `frm` are registered (they would otherwise be combinational decodes
  driving pads) and are debug and handshake aids; with `ui_in` fully used by
  `rom_data` and `uo_out` fully used by VGA, `uio` is the only place left.
  The bytes of a shader changing mid-frame are legal (the chip reads whatever
  the pins say) and just draw a mixed frame. **Switching the shader cleanly** (the
  contract, measured in G1-06): `frm` marks the `f` increment only, and rises at
  `(h', v') = (784, 524)`, which is *after* the byte of slot 0 of the first group has
  been fetched. The new shader's **slot-0 byte must be on the `ui_in` pins no later than
  `(h', v') = (783, 524)`** (the clock where `rom_addr = 15` of the rotated image is
  read), and the switch should fall on a **group boundary** (a multiple of 16 clocks).
  The safe window is therefore the whole vertical blanking, about 36,000 clocks
  (lines 480..524 less the last pre-roll), and `vsync_n` falling is a ready trigger. What
  a late switch draws, for the first group of line 0 only (all later groups are clean):

  | new data on the pins from | first group of line 0 |
  |---|---|
  | `h' <= 783` of line 524 | the new shader, clean |
  | 784 (one old byte: slot 0) | old slot 0, then new slots: wrong (shows 3 in the G1-06 test) |
  | 785 (two old bytes) | old slots 0 and 1, then new: wrong (shows 48 in the G1-06 test) |

  An optional hardware change would make `frm` a usable trigger: decode it at
  `(767, 524)` instead (a different constant, about +3 to 4 cells); it is **not built**
  (open question O11).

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
| **Measured (G1-04)**: `ig1_lane` as built | register file 118, ALU 167 (adds `eq`, `lt`, `cond`; 164 estimated), `RDS` 24, op build and result routing 19, mask and write-enable gating 9 + 1 `BUF`, `c` and `d` 24, `moff` 1 | **363** | **45** |
| **Measured (G1-04)**: `ig1_lane_alu` alone | 10 `MUX2` per bit, adder 40, conditioning 8, logic 24, `NOT` 10, `eq`/`lt`/`cond` | **167** | 0 |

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

*The table below is the pre-measurement estimate, kept so the error of the method is visible; the measured figures follow it.*

| Instance | Lanes x W | Cells before glue | With +10% glue | Flops |
|---|---|---:|---:|---:|
| **G1** | 4 x 8 | 4 x 352 + 345 = **1,753** | **~1,930** | 229 |
| G1-2L | 2 x 8 | 2 x 352 + 333 = 1,037 | ~1,140 | 139 |
| G0 | 4 x 4, Ingot-4 blocks | 4 x 219 + 375 = 1,251 | ~1,380 | 169 |
| G0-2L | 2 x 4 | about 810 | about 890 | 109 |

(The shared part is 329 cells from 6.3 plus 16 for the `ir` (8), the two sync
inverters, the `grp`/`frm` strobes and the `hold` synchroniser; the 2-lane
shared part is 12 cells smaller for a 2:1 colour mux.) G0 per lane: `ingot4_alu`
109 + `acc_cy` 10 + 4 x 4 regfile 50 + operand and write muxes 12 + `RDS` 12 +
mask 10 + `c` 8 + `d` 8 = 219; its decoder is the Ingot-4 decoder 78 plus about
30 for the new ops.

**Area in gate-equivalents, not cells.** A flop is not a gate: a sky130 reset flop (`dfrtp_1`)
is about 25 um2 against about 3.75 um2 for a NAND2, so about 6.7 GE. The estimate this
section carried before G1-07 was about 4,300 GE (roughly 16,000 um2) for G1 and about 2,500 GE
for G1-2L, from 229 flops at about 5.5 GE plus about 1,520 combinational cells at about 2 GE.
It is replaced by the measurement below.

**Measured (G1-07, `code/programs/rust/ingotg1-verilog-votes`).** The Verilog is what
`hnl-verilog` writes for `build_top(4, 8)` and `build_top(2, 8)`; Yosys 0.33 and Verilator 5.020;
the receipts are `results/g1.json` and `results/g1_2l.json`, byte-checked by that program's
`check` without any tool. External votes: no evidence rung is raised. No sky130 liberty file
was used, so there is **no um2 from a library**; the unit is the gate-equivalent of a
transistor model, defined below.

| | G1 `(4, 8)` | G1-2L `(2, 8)` |
|---|---:|---:|
| HNL cells, flattened (constants and 64 / 30 `BUF`s included) | 1,846 | 1,076 |
| flip-flops, Yosys = HNL | 229 | 139 |
| Yosys generic flow (`proc; flatten; opt; techmap; opt`), cells | 1,558 = 1,329 + 229 | 945 = 806 + 139 |
| Yosys cmos flow (`synth; dfflegalize; abc -g cmos`), cells | 1,836 = 1,607 + 229 | 1,096 = 957 + 139 |
| cmos transistors, combinational (`stat -tech cmos`) | 9,838 | 5,588 |
| **gate-equivalents, `ge_cmos`** | **3,986** | **2,324** |
| cell area at 3.75 um2 per GE, `um2_cmos` | 14,948 um2 | 8,714 um2 |
| the 6.4 rule of thumb on the generic count, `ge_spec6` | 3,918 | 2,377 |
| Verilator `-Wall` | 16 `UNUSEDSIGNAL`, all allowed | 16 `UNUSEDSIGNAL`, all allowed |
| equivalence of the writer's Verilog with the synthesised netlist, generic and cmos | agree | agree |

* **Unit.** `ge_cmos = T/4 + (20/3) F`: `T` the transistors Yosys counts for the
  combinational cells (NAND2 = 4), `F` the flip-flops, each 20/3 GE (a `dfrtp_1` over a NAND2).
  `ge_spec6 = 5.5 F + 2 C` with `C` the combinational cells of the generic flow. Both are
  **models**: the transistor count takes an inverter as half a gate (about +100 GE for G1's 201
  inverters), ignores placement buffers, the clock tree and filler, and enable flops are
  legalised to a plain reset flop plus a mux. The two models agree within 2.5%. Treat either as
  about +/-10% of a mapped cell area; the hardening run decides.
* **The estimate was about 7% high** for both instances (3,986 against about 4,300 GE and 2,324
  against about 2,500 GE). Of the 1,846 HNL cells, 64 `BUF`s are plain wire aliases, 10 are constants,
  8 are dead, and in the generic flow 156 `MUX2` + `DFF_R` pairs become enable flops.
* **The dead cells.** Eight cells of the netlist are read by nothing, the same eight in both
  instances: six `AND4` decoder product terms with no control line and the two top carry-outs
  of the `h` and `v` counters of the `vga-timing` brick. Verilator reports their nets and `ena`
  and `uio_in[7:0]` except bit 6 (`UNUSEDSIGNAL` x 16); `opt_clean` deletes the cells.
* **Fit against the tile budget.** See open question O1 in section 11, which carries the input
  to the owner's decision. G1 does not fit a 1x1 tile; G1 fits a 1x2 tile; G1-2L fits a 1x1 only
  at a utilisation the repository's figures leave open.

### 6.5 The rule

**Yosys `stat` on the Verilog that `hnl-verilog` writes decides the real
number** (PF46 section 9, "Honest accounting"), before any package decision
**and before the per-configuration proofs**: the Verilog + Yosys spike is slice
G1-07, right after the top level (G1-06), so G1 vs G1-2L is decided early, and
the Tiny Tapeout tile limits are re-read from the current documentation at that
time. Section 6.4 now carries that figure (G1-07, measured). The fallback
trigger of section 1.3 is evaluated against *that* figure, not against the old
estimate. **Not yet done:** the tile limits could not be re-read from the current
Tiny Tapeout documentation (the host was unreachable from the session that ran
G1-07), so O1 below carries the two tile sizes the repository already holds and
marks both unverified.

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
| P1 | **Lane ALU** equals its spec for every `(op, a, b)` | `enumerated`, `domain: full`, plus `sat-drat` miter | 4 op bits + 8 + 8 = 2^20 inputs | change `ADD` carry-in; swap `SHL`/`SHR`; make `CMPLT` signed | `exhaustive` and `checked` |
| P2 | **Decoder** is total and correct: every byte 0..255 yields the table row of section 2.3 (reserved bytes are `NOP`, `go = NOT done_eff` gates every state-changing line) | `enumerated`, `domain: full` + miter | 2^8 x 2 (`done`) = 512 | drop one reserved code to a real op; ignore `done_eff` | `exhaustive` and `checked` |
| P3 | **Lane step** (registers, `c`, `moff`) equals the scalar spec `lane_step` for all state and inputs | `sat-drat` miter on **a cut of the real chip, once per lane** (`tt_um_ingot_g1_lane{k}`, rows `top/lane{k}-step`): the 9 front flops and the 45 flops of `u_lane{k}` kept, the 28 flops of the timing brick and the frame counter free; the specification reads `t = h[3:0]`, `x`, `y` from the P6b decode function, `f`, `lane_id = k` and `rst = NOT rst_n` | 91 AIG bits (37 input, 54 state), 420 to 435 cells each: SAT, not enumeration | wire `OUT` to the wrong register field; and, planted in `build_top`'s instance wiring: cross `mset` and `mnot`, give lane `k` the `x` of lane `3 - k`, make `lane_id` `k + 1` (`tests/wiring.rs`) | `checked` |
| P4 | **Mask semantics**: for every lane, state and byte: (M1) a predicated op with `m_eff = 0` leaves `r0..r3` and `c` unchanged; (M2) with `m_eff = 1` the result equals the unpredicated scalar result; (M3) the mask update table of section 2.4 (forcing at `t = 0`, `CMP` as AND, `MNOT` as exact complement, `MSET`); (M4) `END` sets `done`, `done` freezes every lane write, **and `done_eff = done AND NOT start` clears it at slot 0 (a slot-0 byte that is not `END` runs)** | `sat-drat` miter of the same four chip cuts (the lane and the shared `done` logic, rows `top/lane{k}-mask`) against the mask rules stated separately in the shape of 2.4 (the vector machine of 7.4 at one lane) | as P3 | write `c` ignoring the mask; make `CMP` replace rather than AND; let `MNOT` read the raw `m`; make `END` not freeze `OUT`; **never clear `done` (stuck after the first `END`)**; **clear `done` one slot late** | `checked` |
| P5 | **Lane non-interference, one step** (7.3) | **4** two-copy SAT miters: lane `i` fixed (state equal; the copies share the 43 non-display shared flops, lane `i`'s flops and all inputs), all other lanes free to differ; the six colour flops are free per copy and **not compared** (their next value reads every lane's `d` by design, P5s (c)); the compared next-state bits are lane `i`'s 45 flops **and** the 43 shared flops other than the six colour flops | the two-copy product of the flat top's next-state logic (`noninterference::miter`): about 1,550 cells, 388 input bits, 88 compared bits | cross-wire lane 0's `r1` read port to lane 1's `rs` mux; feed lane 2's `moff` into lane 3's write enable; (the shared side, by the other lanes' miters) feed a lane's `moff` into `done`, feed a lane's `d` into `grp`; (tests only, not receipt controls) `done` reads a colour flop, SAT on all four miters; lane 0's `moff` reads a colour flop, SAT on lane 0's miter only | `checked`; on the real chip the XOR of the two copies hashes to the constant 0, so the receipt row is a **collapsed miter** (a trivially unsatisfiable CNF), which is the expected result for a sound chip |
| P5s | **Lane non-interference, structural** (7.3): the cones of `h, v, f, done, ir, rom_addr, grp, frm`, the sync flops contain **no lane flop**; the colour output flops depend on lanes only through `d[h[3:2]]` (structure: `shown` reads exactly the four `d[b]` and `h[2]`, `h[3]`; function: six enumerated rows `top/display-b{b}`); each lane reads only shared nets and its own | graph traversal of the flat netlist (cone of influence); the display function by `enumerated`, `domain: full`, on a cut of the real chip per colour bit | the whole netlist; 2^6 per colour bit | feed a lane's `moff` into `done`; feed lane 1's `d` into the `grp` strobe; the display select on `h[1:0]` (structure) or on `{h[2], h[3]}` (function) | reported under the **`structural`** kind, not `exhaustive`; the display rows are `exhaustive` and `checked` |
| P6a | **Timing brick next-state**: `(h, v) -> (h', v')`, `line_end`, `frame_end` (canonical) | `enumerated`, `domain: full`, on the brick's sub-module | 2^20 | `h` wraps at 798 or 800; `v` wraps at 524 | `exhaustive`; **a brick proof: `gate/brick/vga-timing/...` in `brick-proofs`, cited by G1 through `bricks.lock`** |
| P6b | **Glue counters**: `(f, hold_s, wrap-decode) -> f'` and the lead decode (`g`, `y_comp`, `f` increment point) | `enumerated`, `domain: full`, on `ig1_lead` sub-modules | 2^10 (`f`), 2^20 (`g`, `y_comp` from `(h', v')`) | `f` increments every line; `g` without the +1; `y_comp` without the next-line step | `exhaustive` (chip proof, `ingotg1-proofs`) |
| P6c | **Brick decode**: `(h, v) -> (hsync, vsync, active)` | `enumerated`, `domain: full`, on the brick's decode sub-module (before any output flop) | 2^20 | hsync 95 clocks; vsync polarity; `active` one clock long | `exhaustive` (`gate/brick/vga-timing/...`, cited) |
| P6d | **Timing at the pins** (7.5 T-d), brick plus glue | from-reset simulation against the spec (**not a `bmc` claim**: `MAX_BMC_DEPTH` is 32); every pin every clock, the colour against the closed forms of the eight golden shaders | 841,600 clocks (two frames and two lines) | any P6a-c sabotage; the display select on the wrong counter bits; the `hold` pin read from another `uio_in` bit | `tested`; the weakest part of the timing contract is reported as `tested` |
| P7 | **Shader budget** (7.6) | structural + enumeration: a cut of the real chip (`rom_addr`, `start`, `dload` and the next-state function of `h`) against the specification, all values of `h` | 2^10 values of `h` | group wraps at 15 instead of 16; `h` wraps at 798 or at 800 | `exhaustive` |
| P8 | **Reset**: every flop reaches its documented value after one reset clock, including `moff = 0`, `done = 0`, `ir = 0x00`, `h = v = f = 0`, `hs = vs = 0` (**sync pins high**) | `reset`, first form (VER18 section 5.3) | all 229 flops | reset `done` to 1; store sync active-low | `checked` |
| P9 | **Per-lane refinement** (stretch): `ig1_lane` refines the *per-lane* Warrant machine of 7.4 at `K = 1`; the vector result comes from the 7.3 composition lemma | `refine` (VER18 section 5.6) | one lane, about 85 input bits | any P3/P4 sabotage | `checked` |
| P10 | **Hostile ROM**: any image, any bytes, runs bounded with no panic; reserved bytes `NOP` | tests + P2 | 2^8 per byte; random images | n/a | `tested` |

Sizing note (M3): `hw-proof`'s enumeration limit is on *words times AND
nodes* (`MAX_ENUM_WORK`, 2^30), not just on input bits, and `hw-proof/src/limits.rs`
itself uses a 29-bit adder as its example of something that does not fit.
So the timing brick and the glue are built as **sub-modules** (the brick's
next-state and decode, `ig1_lead`'s counters) such that no enumerated cut includes the eight
output flops (37 bits), and each cut is 2^20 or less.

### 7.3 Lane non-interference, and why proving one lane then suffices

*Statement.* For lanes `i != j`, the next value of every flop of lane `i`
(`r0..r3`, `moff`, `c`, `d`) is a function of **lane `i`'s own state and the
shared signals only**; and, the other direction, **nothing shared depends on any
lane**, and the pixel pins see a lane only through its display register.

*Why proving one lane suffices (a composition lemma whose premises are
machine-checked):*

1. **The function of a lane.** All four lanes are instances of the *same*
   module `ig1_lane`, which has `lane_id` as an **input port**. P3 and P4 are
   checked **on the chip itself**, once per lane: each of the four cuts keeps
   the real instance `u_lane{k}` with the wiring `build_top` gave it (its `x`,
   its `lane_id` constant `k`, the decoder lines, the strobes), and checks that
   the instance's next state equals the spec `lane_step(own state, shared, k)`
   for every `(h, v, f)`, every `ui_in`, every state of the 54 flops and `rst_n`.
   So **the function of every lane, as wired, is established four times, one
   cut per lane**, and a fault in the top's instance wiring is seen
   (`tests/wiring.rs` plants three). An earlier version of this slice checked
   one hand-wired harness and so did not see the wiring.
2. **The wiring of the top: P5s (structural).** A total traversal of the flat
   netlist asserts (a) every net read by lane `i`'s instance is a shared net or
   an output of lane `i`'s own instance, and `lane_id` is tied to the constant
   `i`; (b) the cones of influence of `h, v, f, done, ir, rom_addr, grp, frm` and
   the sync flops contain **no lane flop** (so a lane cannot perturb the timing,
   the fetch or the strobes: the *shared* side is lane-free); (c) the colour
   output flops depend on lane flops only through `d[h[3:2]]`. This closes the
   direction a one-step miter does not see (lane to shared state, and the
   multi-step consequence). It is reported under the **`structural`** evidence
   kind, with its own sabotage controls (a lane's `moff` fed into `done`).
3. **The miters back the structural check (P5).** **Four** miters, one per
   lane: two copies of the top share every shared input, **the 43 non-display shared flops**
   and lane `i`'s state, while all *other* lanes' states **and the six colour flops** are free per copy and may differ (the colour flops are not compared);
   the question is whether any lane-`i` flop's next value, or any shared flop's (the 43 that are not colour flops), can differ. UNSAT,
   certified by DRAT and re-checked by `drat-check`, is the machine-checked
   statement; it assumes no symmetry. (A pair `(i, j)` miter is the special case
   where only lane `j` differs; fixing `i` and freeing all the others covers all
   `j` at once, so 4 miters replace the 12 ordered pairs.)

From (1), (2) and (3): lane `i`'s next state is `lane_step(own, shared, i)` and
depends on nothing else, and the shared side depends on no lane. Proving one
*lane module* checks every lane's behaviour; the structural check and the four
miters check that the four copies do not touch each other.

### 7.4 The Warrant vector machine (mask semantics)

*What it is.* The specification of the shader array, written once and used
twice: as a Rust model on `hw_proof::BvDomain` (`ingotg1-isa`, section 9), and,
when #20811 lands (`machine` and `refines`, VER04w section 15), as a Warrant
`machine` over `Bits<N>` in `contract.ingotg1-isa.step`. The Rust form comes
first (as `ingot4-isa` #20805 preceded the Warrant machine #21020).

*The machine is written per lane, not per array.* The Warrant `max_input_bits`
ceiling is **160** (VER04w section 12); a 4-lane machine would be about 215
input bits (4 x 46 state bits plus the ext inputs). So the Warrant machine is
**one lane with `lane_id` as an `ext` input** (about 85 bits), and the vector
result is obtained from the section 7.3 composition lemma rather than from a
4-lane document. (Raising the ceiling is the alternative; it is a VER04w change,
not made here.)

*Shape (the syntax is illustrative: #20811 owns it).*

```text
   fields   (all Bits<N>, N <= 16)
     r0 r1 r2 r3 : Bits<8>     moff : Bits<1>     c : Bits<6>     d : Bits<6>     done : Bits<1>     (8 fields)
   ext      byte : Bits<8>   g : Bits<6>   y : Bits<8>   f : Bits<8>   t : Bits<4>   lane_id : Bits<2>

   step(state, ext) = lane_step(state, byte, 4*g + lane_id, y, f, lane_id, t)
```

`W = 8` only, one Warrant document per configuration (VER04w section 15.3). The
vector semantics ("four lanes, no interaction") is then `ig1_array = lane x 4`
with `lane_id = 0..3` and the shared signals broadcast, which is exactly what
P5s and P5 check on the netlist. The Rust `BvDomain` model **is** also written
for the 4-lane array, so the 4-lane netlist can be compared with it directly (a
SAT miter, not a Warrant document). *Mask claims* `M1` retention, `M2` agreement
with the scalar result, `M3` the mask update, `M4` the `done` rules: each is a
miter in 7.2 row P4. The refinement `refines(ig1_lane, lane_machine, abs, inv, 1)`
(P9) uses a wiring-only `abs` and the invariant "`done` implies no lane flop has
changed since `END`, except `d` at slot 15" (1-induction) as `inv`.

### 7.5 The timing contract

*Stated in stored coordinates, restated at the pins:*

> **T1 (rates).** `h` counts `0,1,...,799,0,...`; `v` increments exactly when
> `h` wraps, counts `0..524`, wraps; `f` increments exactly when both wrap and
> `hold_s = 0`.
> **T2 (pulses at the pins).** `hsync_n` is low for exactly 96 consecutive
> clocks every 800; `vsync_n` is low for exactly 2 x 800 consecutive clocks every
> 420,000; both are high otherwise **and in reset**. The visible colour is
> non-zero only inside an `active` window of exactly 640 consecutive clocks on
> 480 consecutive lines.
> **T3 (porches).** Between the active window and the next `hsync_n` falling
> edge there are exactly 16 clocks, and between the `hsync_n` rising edge and
> the next active window exactly 48; vertically, 10 lines before and 33 after
> the `vsync_n` pulse. (On the stored-coordinate realisation vsync edges lead by 16 clocks, 4.2; on the brick path, 4.6, they do not.)

*Checks:*

> **Where these proofs live.** T-a to T-d for the generic brick (canonical
> coordinates) are **brick proofs** in `brick-proofs` under
> `gate/brick/vga-timing/...`, and `ingotg1` cites them through `bricks.lock`; only
> the glue (`ig1_lead`) is checked in `ingotg1-proofs`. The contract text and the
> VGA numbers of this section stay here as the chip's requirement on the brick.

* **T-a: next-state, split (P6a, P6b).** `(h, v) -> (h', v')` and the wrap
  detect, by **enumeration over all 2^20 `(h, v)` values** with `domain: full`,
  *including the unreachable states* `h >= 800`, `v >= 525` (the spec defines
  them: they go to 0, so a corrupted counter self-heals). Separately,
  `(f, hold_s, wrap) -> f'` over 2^10. The two are different sub-modules so no
  enumerated cut is large (7.2 sizing note). Rung `exhaustive`.
* **T-b: the decode functions (P6c).** `(h, v) -> (hs, vs, active, start, dload,
  rom_addr)` against the spec, all 2^20 values, `domain: full`, on the decode
  sub-module before the output flops. Rung `exhaustive`.
* **T-c: the pin-level statement (T2, T3) about the spec machine.** Run the
  *spec* (a few lines of integer code) for two frames and check the run lengths
  and gaps. Cheap; `tested`; it checks the *spec* encodes the VGA numbers,
  independent of the netlist.
* **T-d: the netlist against the spec at the pins (P6d).** Simulate the chip
  from reset for two frames and two lines (841,600 clocks; the two lines are
  where the last `f` is seen) and compare **every pin every clock** with the
  spec, the colour against the closed forms of the golden shaders (section 8).
  **Orbit closure applies to `(h, v)` only** (state at clock 420,000 equals
  state at clock 0 *in `(h, v)`*, checked); `f` is not periodic over one frame,
  so the run holds `hold` low through frame 0 (`f` increments once, seen in
  frame 1) and high from frame 1 (the increment at the end of frame 1 does not
  happen, seen in the first lines of frame 2). One run therefore checks both
  `f`'s increment and `hold`, and a `hold` pin read from the wrong `uio_in` bit
  fails it.
  This is a **from-reset simulation, not a `bmc` claim** (`hw-proof`'s
  `MAX_BMC_DEPTH` is 32, so it cannot be recorded as `bounded(840000)`): it is
  reported `tested`, and the timing contract's overall rung is the **weakest of
  its parts, `tested`**, until `hw-proof` can express "the spec orbit closes" as
  an invariant claim.
* **Sabotage:** hsync 95 clocks; polarity flipped; `h` wraps at 798 or 800;
  `v` wraps at 524; active window one clock too long; `hs` stored active-low
  (pins low in reset); the display select on `h[1:0]` or on `{h[2], h[3]}`; the
  `hold` pin read from another `uio_in` bit. Each must fail T-a, T-b or T-d
  with a replayable counterexample (T-d: the first mismatching clock).

### 7.6 The shader budget check

> **B1.** `rom_addr = h[3:0]`, `start = (h[3:0] == 0)`, `dload = (h[3:0] == 15)`
> and for every legal `h` (0..799): `next(h)[3:0] = (h[3:0] + 1) mod 16`.
> **B2.** The ROM image type holds at most `16` bytes and `GROUP_CLOCKS == 16 ==
> ROM_BYTES` as a compile-time assertion shared by the timing brick, the
> assembler and the validator.

B1 is a statement about 800 values, enumerated (rung `exhaustive`; the claim enumerates all 1024 values of `h`, with the specification saying that an unreachable `h` goes to 0, and B1's last clause is then the arithmetic of the specification on the 800 legal ones); it is true
because `800 = 50 x 16`. Sabotage: a counter that wraps at 799 *and* resets
the low nibble (slot 15 appears early on the next line) fails B1. B2 is a
constant assertion and a unit test on `ShaderImage::new`.

**As implemented (G1-10), a divergence from the B2 text above.** The constants `GROUP_CLOCKS` and
`ROM_BYTES` do not exist as shared names: this program edits no other crate. `ingotg1-proofs`
`budget.rs` asserts at compile time (`const _: () = assert!(..)`) that `ingotg1_netlist::SLOTS`
(the chip's clocks per group), `ingotg1_isa::opcodes::SLOTS` (the size of a `ShaderImage`) and 16
agree, and checks at run time that `ShaderImage::new` accepts 16 bytes and refuses 17. The brick
crate and the assembler do not share one assertion; a shared constant is a change to those crates.
`start` of B1 is found in the flat netlist by pattern (the one NOT of the one OR4 over `h[3:0]`),
and the cut does not check that the front end reads that net; P5s (a) and the lane cuts (P3, P4)
cover the consumers.

### 7.7 Reset

P8 as in the table: first form of the VER18 reset claim, listing every flop.
The deliberate choices that `moff`, `done`, `ir` and the **active-high** `hs`/
`vs` reset to 0 make "all flops 0" the reset image, so the claim is one line
(`init = 0`), the cell library needs only `DFF_R`, and the reset pins read
**sync inactive (high)**, colour 0.

### 7.8 Evidence ids (proposals, following ING00 section 6.3)

**As implemented in G1-09** (`ingotg1-proofs`, receipts `receipts/blocks.txt` and
`receipts/top.txt`, one `/miter` row and, where the block is small enough, one
`/exhaustive` row (`domain: full`) per claim): `gate/ingotg1/lane-alu` (P1),
`gate/ingotg1/decoder` (P2), `gate/ingotg1/lead/decode`,
`gate/ingotg1/lead/f-counter`, `gate/ingotg1/lead/strobes` (P6b, three cuts of
`ig1_lead`), `gate/ingotg1/top/reset` and `gate/ingotg1/top/reset-pins` (P8). P5 is the four
rows `gate/ingotg1/top/lane{i}-noninterference`, P7 the rows `gate/ingotg1/top/budget/...`, the display
function of P5s (c) the rows `gate/ingotg1/top/display-b{b}/...`, b = 0..5 (all in `receipts/top.txt`, G1-10). The
claims that are not engine rows are in **`receipts/structure.txt`**, regenerated and compared by
`gen-structure` and `check-structure`, and are **not** rows of `evidence/hw-claims.json` (the manifest reader has
no kind for them): P5s is `gate/ingotg1/structural/noninterference` (kind `structural`), the structural part of P7
is `gate/ingotg1/structural/budget` (kind `structural`), and P6d is `gate/ingotg1/top/pin-timing` (kind `tested`,
with the hash of the pin trace). The multi-step reading of P5 uses the miters **and** P5s (a) and (b), so the manifest's P5 rows lean on P5s in `receipts/structure.txt`, which is not in the manifest. P6d reads `uio_out` and `uio_oe` on simulator lane 0 only, `uio_oe` is not in the trace hash, and the `uio_in` bits other than `hold` stay 0; the colour `shown AND active` gate has only the `tested` P6d row. P3
and P4 are the rows `gate/ingotg1/top/lane{k}-step` and
`gate/ingotg1/top/lane{k}-mask`, k = 0..3, in `receipts/top.txt`: each is made
on a **cut of the real chip** (`tt_um_ingot_g1_lane{k}`, the front end and lane
`k`, the counters of the brick and the frame counter free), because `ig1_lane`
is undefined for control-line combinations the decoder cannot produce and a
claim over the lane alone would be false. The hand-wired harness `ig1_pipe` is
**not** a receipt row; it remains in `ingotg1-proofs` as the carrier of the named
faults of the lane's own hooks (`LaneFault`, `MaskFault`). A lane row records the hash of the
**cut**, not of the chip; the chip's hash is only in the `top/reset` row, and the link "this cut came
from that chip" exists because `check-top` regenerates both from one `top` (a test pins the
committed rows to a chip and cuts built at test time). The timing brick's rows are not cited yet: no `bricks.lock`
exists in the repository, so the evidence rows carry no `brick_cites`. P10 is a
test (`tested`), not a row. The `lt` flag of the lane ALU is the comparison only
in subtract mode (`op[1] = 1`); outside it P1 states the adder's own carry
complement, which the lane never reads (P3/P4 check that). The names below are
the earlier proposals.

`gate/ingotg1/truth-table/lane-alu`, `.../decoder`; `gate/ingotg1/drat/lane`,
`.../mask`, `.../noninterference`; `gate/ingotg1/structural/noninterference` (P5s); `gate/ingotg1/step-equivalence/array` (P9);
`gate/ingotg1/structural/lane-wiring`, `.../budget`; `gate/ingotg1/reset/core`;
the timing brick's own evidence is `gate/brick/vga-timing/...` (owned by
ING05's `brick-proofs`, cited through `bricks.lock`, **not**
`gate/ingotg1/timing/...`); the glue's is `gate/ingotg1/truth-table/lead-glue`;
`gate/ingotg1/step-differential/lockstep`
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

**Directed tests (not golden images).** Two more programs are run by the
lock-step and the renderer alongside S1-S6, because S1-S6 use neither `MSET` nor
a nested compare:

| # | Name | Source | Bytes | `C(x, y, f)` |
|---|---|---|---|---|
| T1 | `MSET`: two sequential `if`s | `RDS r0,X` ; `LDI r1,1` ; `AND r0,r1` ; `LDI r2,0` ; `LDI r3,3` ; `OUT r3` ; `CMPEQ r0,r2` ; `LDI r3,12` ; `OUT r3` ; `MSET` ; `CMPEQ r0,r1` ; `LDI r3,3` ; `SWP r3` ; `OUT r3` ; `END` | `D0 91 31 A0 B3 E3 62 BC E3 E4 61 B3 CF E3 FF` | `12` (green) if `x` even, `48` (red) if `x` odd |
| T2 | nested compare | `RDS r0,X` ; `LDI r1,6` ; `SWP r1` ; `LDI r2,13` ; `LDI r3,0` ; `OUT r3` ; `CMPLT r0,r1` ; `CMPLT r2,r0` ; `NOT r3` ; `OUT r3` ; `END` | `D0 96 C7 AD B0 E3 71 78 CE E3 FF` | `63` if `14 <= x < 96` else `0` |

Without the `MSET` in T1 the second compare would AND with the first mask (even
AND odd = empty) and odd lanes would stay blue, so the test fails if `MSET` is
broken. T2's second `CMPLT` narrows the first mask (`m <- m AND (13 < x)`), the
nesting-downward rule of 2.4; the boundary `14` splits group 3 (`x = 12..15`), so
it diverges inside a group. Both define every register and `c` under the full
mask before use (2.5). Bytes: `LDI r1,1 = 0x91`, `LDI r2,0 = 0xA0`, `LDI r3,12 =
0xBC`, `AND r0,r1 = 0x31`, `CMPEQ r0,r1 = 0x61`, `SWP r3 = 0xCF`, `LDI r1,6 = 0x96`,
`LDI r2,13 = 0xAD`, `CMPLT r2,r0 = 0x78`.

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
  `build_array`, `build_lead` (the `vga-timing` brick lives in a kit crate, ING05;
  the chip crate wires it and adds the lead glue), `build_top(lanes, w)` for `lanes in {2, 4}`,
  `w in {4, 8}`. A harness `TopGpu` mirrors `ingot4-netlist`'s `TopCpu`: feed
  `rom_data` from a 16-byte image, tick the clock, read pins. **A word on
  "lanes":** `hardware-vm::hnl` already has *simulator lanes* (the 64 bit-parallel
  copies of a design, `HnlSimulatorG<u64>`); those are unrelated to the GPU's four
  lanes. The spec and the code name them "simulator lanes" and "GPU lanes". They can
  be used together: 64 *independent frames or scanlines* (each with its own `f`)
  can be simulated at once by loading counter state per simulator lane, which is
  how a whole-frame render stays fast.
* **Lock-step.** `cpu-lockstep`'s `Oracle` trait and `ArchState` are
  Ingot-4-shaped (`REGISTER_COUNT = 16`, `acc`, `stack`). **G1 uses a G1-local
  per-clock 4-lane harness** (slice G1-08) with the same first-divergence report
  and mutation-test hook; generalising `cpu-lockstep` to an associated state type
  is deferred to Ingot-8, where a second user justifies it. The lesson from
  Ingot-4 applies: **a lock-step that reads only flop state never sees faults in
  output pins, gating or reset**
  (`lessons.d/a-lock-step-that-reads-only-flip-flop-state-never-sees-faults.md`),
  so the harness must also compare the **pins** every clock, run a "dirty" netlist
  (random initial register contents, since registers are not cleared per group)
  and run past `END`.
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

One PR per slice, in dependency order. Slices are named **G1-00..G1-13** so
they do not collide with the shader ids S1..S6. Sizes are rough (S = under 300
lines, M = 300-1,000, L = more). **H** = mechanical, suitable for a fast model
once the spec is fixed; **D** = design-heavy. All slices are **Rust only**; none
touches the frozen Python `hardware-vm` HNL simulator or `nibble4-netlist`. **O5
(the ROM device) is decided before G1-01**, because it fixes `rom_addr` and the
image rotation.

| # | Slice | Acceptance criteria | Size | Kind |
|---|---|---|---|---|
| G1-00 | **This spec** (GPU00) + the ING00 pointer | merged; owner has answered the owner-marked questions of section 11 or accepted the defaults (met: defaults accepted 2026-12-15, section 11) | S | done |
| G1-01 | **Pointer: the ING05 `vga-timing` brick slice (B14, moved early).** G1 owns no timing-brick code; it waits for the brick and cites its `brick-proofs` receipts (`gate/brick/vga-timing/...`) through `bricks.lock` | the brick exists with the generic interface (`clk rst -> h v hsync vsync active line_end frame_end`, total next-state) and its receipts; the requirement text of section 7.5 is met by it | (ING05) | D |
| G1-02 | `ig1_mask`: **chip-local** mask unit (`moff`, forcing at slot 0, `CMP`/`MSET`/`MNOT`, `done_eff`, write-enable gating) | exhaustive over its small input space; sabotage (replace-not-AND, raw-`m` for `MNOT`, `done` never cleared). **Sequenced after G1-03**: it depends on the `m_eff`/`done_eff` semantics that G1-03's model fixes | S | H |
| G1-03 | `ingotg1-isa`: `lane_step` on `BvDomain`, 4-lane wrapper, assembler (with the image rotation), validator (2.5), `ShaderImage`, the closed-form reference and the plain interpreter | every row of 2.3 unit-tested at 8 bits; goldens and T1, T2 assemble to the bytes of section 8; validator rejects the counterexample of 2.5; >95% line and branch | M | D |
| G1-04 | Lane datapath `ig1_lane` (`lanes`, `W` parameters): regfile via `datapath::regfile`, `ig1_lane_alu`, `RDS` mux, compare, `c`/`d`; **chip-local** | lane netlist equals `lane_step` on random state (64 per call); P1 exhaustive; counts in the README | L | D |
| G1-05 | Shader decoder `ig1_decoder` (+ `done`, `ir` capture), generated from the ISA table; chip-local | P2 exhaustive over 512; every byte decodes | M | H |
| G1-06 | `build_top(lanes, w)` + `TopGpu`: brick, `ig1_lead` glue, decoder, lanes, display mux, output registers, pin map of section 5 | S1..S6, T1, T2 give the right colours at sampled `(x, y)`; counts table (cells, flops); reset check (sync pins high) | L | D |
| G1-07 | **Verilog + Yosys `stat` spike** (`hnl-verilog`, Verilator lint, Yosys equivalence) | the Yosys figure replaces section 6; **G1 vs G1-2L decided and recorded before any per-configuration proof** (done as a measurement in `code/programs/rust/ingotg1-verilog-votes`; the decision itself is the owner's, O1 in section 11) | M | H |
| G1-08 | G1-local per-clock 4-lane lock-step harness; pin comparison; dirty-state and past-`END` runs; mutation hook | model = netlist = plain interpreter = closed form on all goldens at several `f`; mutation sweep kills at least 99% | M | D |
| G1-09 | `ingotg1-proofs`: P1-P4, P8, P10 (and the glue proof of P6b), receipts and `evidence/hw-claims.json` | receipts regenerate byte-identically; `check` re-verifies; every control SAT with replay | L | D |
| G1-10 | Non-interference P5 (4 miters) and P5s (structural), budget P7, P6d simulation wired in | 4 miters UNSAT with DRAT accepted; cross-wire and `moff -> done` sabotage rejected; B1 enumerated | M | D |
| G1-11 | `ingotg1-render`: frame renderer, reference images, VCD | pixel-exact against the closed-form image for S1..S6, T1, T2 at the listed frames; writes PPM; capability-limited | M | H |
| G1-12 | Per-lane Warrant machine + `refines` (needs #20811) and P9 | the Warrant machine and the Rust `BvDomain` lane model checked equal by one miter; refinement `checked`; **or** P9 recorded `pending` | L | D |
| G1-13 | Tiny Tapeout package `tt_um_ingot_g1` (after #21022 settles the test-bench choice, and after the O7 name clearance) | passes the template lint/test/harden CI; submission and payment remain owner actions | M | H |

Dependencies: G1-02, G1-03 and the ING05 brick (G1-01) start together, with G1-02
landing after G1-03; G1-04 needs G1-03 and G1-02; G1-05 needs G1-03; G1-06 needs
G1-01, G1-04, G1-05; G1-07 needs G1-06; G1-08 and G1-11 need G1-06 and G1-03;
G1-09 and G1-10 need G1-04, G1-05, G1-06 (and the O1 decision from G1-07 for which
configurations to prove); G1-13 needs G1-07 and #21022. The quality gates of ING00
section 9 apply to every slice; a gate not met is recorded **pending**, never
skipped.

---

## 11. Open questions, with recorded defaults

Each question has a **recorded default** that the spec assumes; the column
"Owner?" marks the ones that genuinely need the owner (money, hardware, names).
On 2026-12-15 the owner answered these questions with "Accept all defaults";
the last column records that per question. Accepting a default does not
settle anything the default itself defers (for example the Yosys figure for O1).

| # | Question | Recorded default | Owner? | Owner decision |
|---|---|---|---|
| **O1** | Area: G1 or G1-2L? | **Parametric G1, decided on an early Yosys figure (G1-07, in gate-equivalents); assume 1x2 tiles.** G1-2L is the pre-registered fallback if the figure exceeds the owner's budget | **Owner** (it costs money) | **Input from G1-07 (measured, not a decision):** G1 is 3,986 GE (about 14,950 um2 at 3.75 um2 per GE, a transistor-model figure), G1-2L 2,324 GE (about 8,700 um2). Against the two tile sizes the repository holds, 16,000 um2 (section 6.4) and 18,000 um2 at 50% to 67% utilisation (ING04, ING07), both unverified: **G1 does not fit 1x1** (83% to 93% of the raw tile); **G1 fits 1x2**, with about 7% margin at 50% utilisation; **G1-2L fits 1x1 only at 54% (16,000 um2 tile) or 48% (18,000 um2 tile) utilisation or better**, i.e. marginal, and fits 1x2 comfortably. The numbers are in `code/programs/rust/ingotg1-verilog-votes/README.md`. The 1x2 default is not contradicted. |
| **O2** | 4-bit or 8-bit lanes? | 8-bit is the product; 4-bit only as a test configuration | no |
| **O3** | Colour depth and PMOD | Tiny VGA, 6-bit colour, pin order of section 5 (from `mole99/tiny-vga` and `TinyTapeout/vga-playground`) | **Owner** confirms they own the PMOD |
| **O4** | Pixel clock and monitor | 25.175 MHz nominal; the design is clock-agnostic (one clock, no dividers) | **Owner**, for the monitor test |
| **O5** | ROM scheme | **Registered instruction byte (8 `DFF_R`), rotated image (0 cells) by default, `(t+1) mod 16` as the alternative**; the source may stream 16 bytes cyclically synchronised by `grp`. Pull-ups on the data pins | **Owner** names the ROM device on the board |
| **O6** | vsync alignment | Moot on the brick path (canonical sync, 4.6); on a stored-coordinate build, accept the 16-clock lead (monitors lock) | no |
| **O7** | Naming and trademark | "Ingot", "Ingot-G1" and "GPU" in a product title are cleared **before G1-13**; no public page or `info.yaml` uses them before that (ING00 section 1 item 4) | **Owner** |
| **O8** | Per-group register clear | Keep the define-before-use rule in the form of 2.5 (covers `r0..r3` and `c`); no clear (saves about 128 cells) | no |
| **O9** | `hold` pin | `hold` on `uio[6]`, with a 2-flop synchroniser; `frm` pulses whether or not `hold` is high | no |
| **O10** | Next step on the GPU branch | `lanes` and `W` stay parametric so G2 can reuse the lane; G2 itself is deferred | no |
| **O11** | `frm` as a shader-switch trigger | `frm` stays at `(784, 524)` (0 cells); the safe window is the vertical blanking (section 5). Decoding it at `(767, 524)`, one group before the slot-0 fetch, would cost about +3 to 4 cells and make "switch right after `frm`" correct; not built, decided with O5 when the ROM device is named | **Owner**, with O5 |
| **O12** | `lane_id` width | Leave it `W` bits wide (decision Q2): the 24 constant-gather `BUF`s of the lane ports fold away in synthesis; revisit only if G1-07 shows them surviving | no | **Measured (G1-07): the `BUF`s do not survive.** A `BUF` is a plain `assign` in the Verilog, a wire alias in Yosys: 0 `BUF` cells after `proc` and in the final netlist, 0 cell pins tied to a constant. The 24 `lane_id` and the 24 `x` gathers (64 `BUF`s in all at G1, 30 at G1-2L) cost nothing; the default stands |
---

## 12. Non-goals and honest scope

* Not a rasteriser, not a general GPU: no triangles, no memory, no texture.
* No claim about analog VGA signal quality (levels, rise time, the DAC or
  resistor ladder on the PMOD): those are off-chip.
* No timing closure, power, DRC or LVS claims (ING00 section 8); the 25.175 MHz
  target is a design intent until the external flow reports.
* Hardware evidence stays at `checked` at most; "proved" is never used.
* The cell, flop and area numbers are **estimates**; the first measured figure
  is the Yosys `stat` of G1-07, and this document is updated with it.
* The nothing-new-in-Python rule holds: the Python `hardware-vm` HNL simulator
  and `nibble4-netlist` are untouched and nothing here depends on them.
