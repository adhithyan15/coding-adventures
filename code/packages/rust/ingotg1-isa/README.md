# ingotg1-isa

**One definition of what an Ingot-G1 lane does in one clock.** Ingot-G1 is the tiny
beam-racing GPU of [`GPU00-ingot-g1.md`](../../../specs/GPU00-ingot-g1.md): four lanes of four
8-bit registers, all fed the *same* instruction byte every clock, one mask bit per lane instead
of branches (predication), and a 6-bit colour register shifted out as the VGA beam passes. This
crate is slice **G1-03** of that spec: the ISA model that every later slice (the lane netlist,
the decoder, the lock-step harness, the proofs, the frame renderer) is checked against.
It is a pure library with no capabilities and no dependency but `hw-proof`.

```text
                  +---------------------------------------------+
   lane state --->|                                             |---> lane state'
   done      ---->|   lane_step<D: BvDomain>                    |
   byte, t   ---->|   written ONCE  (spec 2.3 and 2.4)          |
   X Y F LANE --->|                                             |
                  +---------------------------------------------+
                     |                                   |
            D = Concrete                         any other BvDomain
        64 cases per call                        (e.g. a symbolic one)
```

## What is in it

| module | what it holds |
|---|---|
| `opcodes` | the section 2.2 encoding as data: `Instr`, `decode`, `encode` (total on 256 bytes) |
| `state` | `LaneState<V>` / `ArrayState<V>` generic over the value type, plus scalar twins |
| `step` | `lane_step`, `done_step`, `array_step` (the 4-lane wrapper): the one definition |
| `concrete` | pack scalar cases 64 at a time, `step_cases`, `run_group_cases` |
| `image` | `ShaderImage` (at most 16 bytes) and the **ROM image rotation** |
| `assembler` | the assembler and disassembler |
| `validate` | the define-before-use validator of section 2.5 |
| `reference` | the golden shaders S1..S6, T1, T2 (source, bytes, closed-form colour) |
| `interp` | a plain `u8` interpreter in a deliberately different style |

## The model, in one paragraph

Per clock, `done_eff = done AND t != 0` (an `END` freezes the lanes until slot 0) and
`m_eff = 1 if t == 0 else NOT moff` (every group starts all-active). Register and `OUT`
writes happen only when the lane is live (`m_eff AND NOT done_eff`); `CMPEQ`/`CMPLT` AND their
condition into the mask, `MSET` sets it, `MNOT` complements `m_eff`; every other instruction
leaves `m <- m_eff`. The display copy `d` loads the next value of `c` at slot 15 whatever
`done` says. `RDS X` reads `4*g + k`, so the 4-lane wrapper builds `X` from the 6-bit group
number and the lane number.

## Example

```rust
use ingotg1_isa::assembler::assemble;
use ingotg1_isa::interp::run_group;
use ingotg1_isa::state::ArrayScalar;
use ingotg1_isa::validate::validate;

// S6: red if x < 81 else blue, with a divergent boundary inside group 20 (x = 80..83).
let shader = assemble("RDS r0,X ; LDI r1,5 ; SWP r1 ; LDI r2,1 ; OR r1,r2 ; LDI r2,3 ; \
                       SWP r2 ; LDI r3,3 ; CMPLT r0,r1 ; OUT r2 ; MNOT ; OUT r3 ; END")?;
validate(&shader)?;
let after = run_group(&shader, ArrayScalar::default(), 20, 0, 0);
assert_eq!(after.colours(), [48, 3, 3, 3]);
let rom: [u8; 16] = shader.rom_image(); // rotated by one: rom[a] = slot[(a + 1) % 16]
```

## Assembly syntax

Instructions are separated by a newline or `;`; `#` starts a comment; mnemonics and selectors
are case-insensitive; registers are `r0..r3`; an `LDI` immediate is `0..15` (decimal or `0x`).
`NOP` assembles to `0x00` (`MOV r0,r0`). More than 16 instructions is `AsmError::TooLong`.

## Tests and status

Everything is **checked by tests** (never "proved"): the status word for this crate is
**checked** (and **exhaustive** where stated).

* Every row of spec section 2.3 at 8 bits: the two-register rows over **all 65,536 `(a, b)`
  pairs** (exhaustive) in five contexts (active, masked, frozen by `done`, slot 0, slot 15)
  and over a sample for all 16 `(rd, rs)` pairs; the one-register rows over all 256 values for
  every `rd`; `LDI`, `RDS`, `OUT`, `MSET`, `MNOT`, `END` and the reserved bytes likewise.
* The goldens and T1, T2 assemble to the bytes of section 8; every one passes the validator;
  the validator rejects the counterexample of section 2.5 (`D0 98 71 E0 FF`).
* `lane_step` on a concrete domain, the plain interpreter and the closed-form reference agree
  on every golden (over the whole visible line, the frame wrap and dirty start states) and on
  seeded random sweeps (every byte at every slot, and random 16-byte programs).
* Coverage (`cargo tarpaulin`, LLVM engine, the BUILD command): 665/665 lines, 100%.
  **Branch coverage is pending** (spec section 10 asks for >95% line and branch; tarpaulin
  0.38.1 does not implement `--branch`); line coverage is 100%. The gate is recorded pending,
  not skipped, and the row tests exercise every decode arm.

## Where the spec was ambiguous, and the reading chosen

1. **Assembly syntax.** The spec writes instructions separated by `;` but defines no comment
   syntax. Chosen: newline or `;` separate, `#` comments.
2. **`END` and slot 0.** `END` "holds until slot 0 of the next group" while `m_eff` is forced
   to 1 at slot 0. Chosen: at slot 0 the freeze is lifted (`done_eff = done AND t != 0`) and the
   slot-0 instruction executes normally; an `END` at slot 0 sets `done` again.
3. **`d` and `done`.** Section 2.1 says `done` freezes lane state, section 4.3 says `d` loads at
   slot 15 "whatever `c` holds". Chosen: the `d` load is not gated by `done`.
4. **The mask while frozen.** Chosen: `moff` holds while `done_eff` is set; and since every
   instruction defaults to `m <- m_eff`, even a `NOP` or a reserved byte at slot 0 re-arms the
   mask.
5. **The image rotation.** The spec says the assembler rotates the image. Chosen:
   `assemble` returns the natural slot-ordered `ShaderImage` (so the validator and the
   interpreter see slots), and `ShaderImage::rom_image` / `assembler::assemble_rom` apply
   `rom[a] = slot[(a + 1) mod 16]` over the full 16-byte ring including the `0x00` padding;
   `from_rom_image` is the inverse.
6. **Validator: reserved bytes.** Section 9 says "reserved bytes flagged" and section 2.2 says
   they are defined no-ops. Chosen: a `Warning::ReservedByte`, not a rejection.
7. **Validator: the `0x00` exemption.** Chosen: *every* `0x00` byte is exempt and defines
   nothing, not only trailing padding (it is indistinguishable from `MOV r0,r0`).
8. **Validator: `MNOT` at the full mask.** The spec's "identity and polarity" does not say what
   `MNOT` of the full mask is. Chosen: an *empty* mask; writes under it define nothing; a
   second `MNOT` restores the full mask. A `CMP` under any mask makes a fresh identity (sound:
   `MNOT` is an exact complement of `m_eff`).
9. **Validator: "by `END` or slot 15, whichever executes last".** Chosen: the check is made at
   the first `END`, or after slot 15 when there is none; bytes after `END` are ignored.
10. **`X` range.** The chip shows `x <= 159` but `g` is a 6-bit field; the model is total over
    `g = 0..=63` (`X = 4g + k` fits a byte) and the closed forms are stated for every byte.
11. **Module name.** The assembler module is `assembler`, not `asm`: the capability analyzer
    bans an `asm` path as inline assembly (CAP002).
12. **The effect certificate label.** `effect_certificate.json` carries the label `proved`
    because that is the analyzer's own generated vocabulary for "no effects found"; it is not a
    claim of this crate, which uses only "checked" and "exhaustive".

## Not here

The netlist, decoder, mask unit (`ig1_mask`), proofs, renderer and Verilog are later slices
(G1-02, G1-04..G1-13). The `ir` register's reset value (`0x00`, so slot 0 of the very first
group after reset is a no-op) is a netlist property and is not modelled here.
